//! Skia raster pixmap → softbuffer u32 swizzle (the present step).
//!
//! ## Pixel format invariants
//!
//! - **Skia raster (`new_n32_premul`)** uses the platform's host pixel
//!   format. The actual ColorType is determined at compile time of
//!   `skia-bindings`:
//!     - macOS arm64 / Linux x86_64: `kN32_SkColorType =
//!       kRGBA_8888_SkColorType` → bytes are `[R, G, B, A]`.
//!     - macOS x86_64 / Windows: `kN32_SkColorType =
//!       kBGRA_8888_SkColorType` → bytes are `[B, G, R, A]`.
//!
//!   We canonicalise the readback by asking Skia to convert into a fixed
//!   target `ImageInfo` (`kRGBA_8888_SkColorType`) via
//!   `Surface::read_pixels`. The resulting bytes are always
//!   `[R, G, B, A]`; the swizzle below is then platform-independent.
//! - **softbuffer** (per its 0.4 docs at `lib.rs:170-189`) wants a `u32`
//!   slice where each `u32` reads as `0x00RRGGBB` regardless of platform.
//!   On little-endian targets that means in-memory bytes `[B, G, R, 0]`.
//!
//! ## Swizzle implementation (canonical RGBA8 → 0x00RRGGBB)
//!
//! The blit is little-endian-only (every supported target — macOS,
//! Windows, mainstream Linux — is LE). The implementation panics at compile time
//! on big-endian targets via a `compile_error!` to fail loud rather than
//! silently miscolor.
//!
//! Per-pixel:
//!
//! ```ignore
//! // Canonicalised byte layout after read_pixels into an
//! // RGBA8888 ImageInfo: [R, G, B, A]
//! // softbuffer u32 expectation:        0x00RRGGBB
//! sb[i] = ((R as u32) << 16) | ((G as u32) << 8) | (B as u32);
//! ```
//!
//! Alpha is discarded — softbuffer's u32 layout drops it. That
//! that's fine; widget code paints opaque pixels onto the surface, and
//! transparent regions land as the background color the surface was
//! cleared to.
//!
//! ## Why not [`peek_pixels`] directly?
//!
//! `peek_pixels` exposes the raw N32 layout (which differs by platform
//! and CPU arch — see above). Using `Surface::read_pixels` with a fixed
//! RGBA8 destination `ImageInfo` makes the byte order canonical at the
//! cost of one CPU memcpy. The cost is bounded by `width * height * 4`
//! bytes per frame; on a 4K Retina window that's ~33 MB / frame, well
//! within the per-frame budget for a 2020-era laptop host.
//!
//! ## Stride handling
//!
//! `read_pixels` writes into a destination buffer the caller allocates;
//! the caller's `dst_row_bytes` is what Skia uses. We always pass
//! `width * 4` so the destination is densely packed.

#[cfg(target_endian = "big")]
compile_error!(
    "openapp-paint's Skia raster blit assumes little-endian byte order. \
     Big-endian targets would require a different swizzle. All v0.1 \
     targets (macOS, Windows, Linux x86_64/aarch64) are LE."
);

use skia_safe::{AlphaType, ColorType, ImageInfo, Surface};

/// Swizzle a Skia raster surface into a `&mut [u32]` softbuffer slice in
/// `0x00RRGGBB` form. Reads via `Surface::read_pixels` into a canonical
/// RGBA8 destination so the byte order is platform-independent.
///
/// `dst` length must equal `width * height`. Returns `true` on success,
/// `false` when the surface read fails or the destination length is wrong.
///
/// `width` / `height` are passed explicitly so callers can use
/// `surface.width()` / `surface.height()` (which return `i32`); we
/// validate they fit in `u32`.
pub(crate) fn surface_to_u32_slice(surface: &mut Surface, dst: &mut [u32]) -> bool {
    let width_i32 = surface.width();
    let height_i32 = surface.height();
    if width_i32 <= 0 || height_i32 <= 0 {
        return true; // Nothing to do.
    }
    let width = match usize::try_from(width_i32) {
        Ok(w) => w,
        Err(_) => return false,
    };
    let height = match usize::try_from(height_i32) {
        Ok(h) => h,
        Err(_) => return false,
    };
    let expected = match width.checked_mul(height) {
        Some(n) => n,
        None => return false,
    };
    if dst.len() != expected {
        return false;
    }

    // Canonical destination: RGBA8888 premul. Bytes per pixel: 4. Skia
    // converts from the source N32 layout (RGBA on macOS arm64, BGRA on
    // macOS x86_64 / Windows) automatically.
    let canonical = ImageInfo::new(
        (width_i32, height_i32),
        ColorType::RGBA8888,
        AlphaType::Premul,
        None,
    );
    let mut bytes = vec![0u8; width * height * 4];
    let row_bytes = width * 4;
    if !surface.read_pixels(&canonical, &mut bytes, row_bytes, (0, 0)) {
        return false;
    }

    for (i, chunk) in bytes.chunks_exact(4).enumerate() {
        // Canonical RGBA8: [R, G, B, A]. Discard A.
        let r = chunk[0] as u32;
        let g = chunk[1] as u32;
        let b = chunk[2] as u32;
        dst[i] = (r << 16) | (g << 8) | b;
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use skia_safe::{surfaces, Color4f, Paint};

    /// Round-trip a known color through a 4×4 raster surface and confirm
    /// the canonical-RGBA → 0x00RRGGBB swizzle reads back the right
    /// channel layout. Independent of platform N32 layout.
    #[test]
    fn swizzle_round_trips_solid_red() {
        let info = ImageInfo::new_n32_premul((4, 4), None);
        let mut surface = surfaces::raster(&info, None, None).expect("alloc");
        {
            let canvas = surface.canvas();
            // Solid red opaque.
            let paint = Paint::new(
                Color4f {
                    r: 1.0,
                    g: 0.0,
                    b: 0.0,
                    a: 1.0,
                },
                None,
            );
            canvas.draw_rect(skia_safe::Rect::from_xywh(0.0, 0.0, 4.0, 4.0), &paint);
        }
        let mut dst = vec![0u32; 16];
        let ok = surface_to_u32_slice(&mut surface, &mut dst);
        assert!(ok, "swizzle should succeed");
        // 0x00RRGGBB == 0x00FF0000 for opaque red.
        for (i, &px) in dst.iter().enumerate() {
            let r = ((px >> 16) & 0xFF) as i32;
            let g = ((px >> 8) & 0xFF) as i32;
            let b = (px & 0xFF) as i32;
            assert!(r >= 254, "pixel {i}: red too low: {r}");
            assert!(g <= 1, "pixel {i}: green too high: {g}");
            assert!(b <= 1, "pixel {i}: blue too high: {b}");
        }
    }

    #[test]
    fn swizzle_rejects_wrong_dst_length() {
        let info = ImageInfo::new_n32_premul((2, 2), None);
        let mut surface = surfaces::raster(&info, None, None).expect("alloc");
        let mut dst = vec![0u32; 3]; // wrong: should be 4
        assert!(!surface_to_u32_slice(&mut surface, &mut dst));
    }

    /// Witness: anti-aliased glyph-edge midtones survive the blit.
    ///
    /// POSITIVE-PATH correctness probe for the production
    /// Skia-raster → softbuffer present swizzle
    /// (`surface_to_u32_slice`, the seam at `SkiaPainter::end_frame:799`).
    ///
    /// **What this covers that nothing else does.** The existing
    /// `swizzle_round_trips_solid_red` test feeds a SOLID opaque rect
    /// through the swizzle — every pixel is fully fg, so an alpha-drop /
    /// 1-bit-collapse bug would still pass it. `non_clear_pixel_count_for_test`
    /// reads the PRE-blit Skia surface. And the `OPENAPP_DUMP_FRAME` PNG is
    /// written from `surface.image_snapshot()` (painter.rs:762) — i.e. the
    /// PRE-blit surface — so the subprocess dump harness ALSO never exercises
    /// this swizzle path. No existing test runs anti-aliased GLYPH coverage
    /// (partial-alpha edge pixels) through `surface_to_u32_slice` and proves
    /// the mid-tone gradient survives in the presented `0x00RRGGBB` buffer.
    ///
    /// **The real observable (band-aid-immune).** A dark glyph rasterized
    /// on a light background with anti-aliasing ON produces a population of
    /// partial-coverage edge pixels whose blended luminance lands strictly
    /// BETWEEN the dark ink and the light paper. We assert the presented
    /// post-swizzle u32 buffer still contains all three populations:
    /// background (light), ink (dark), AND a non-empty mid-tone band with
    /// every channel in `[80,200]`. If the swizzle dropped alpha in a way
    /// that collapsed coverage to 1-bit, or otherwise destroyed the AA
    /// gradient, the mid-tone band would be empty and this FAILS — that is
    /// the regression this guards, and it cannot be satisfied vacuously
    /// (the assert needs genuine intermediate values produced by the
    /// rasterizer, not constants).
    #[test]
    fn aa_glyph_edge_midtones_survive_blit() {
        use skia_safe::{Color, Font, FontMgr, FontStyle, Point};

        // Reasonably large surface so a big glyph has a long AA edge and
        // therefore a healthy population of partial-coverage pixels.
        let w = 96i32;
        let h = 96i32;
        let info = ImageInfo::new_n32_premul((w, h), None);
        let mut surface = surfaces::raster(&info, None, None).expect("alloc");

        // Resolve a real platform typeface via a family-chain fallback:
        // walk a family chain, then the platform default, then the first
        // family in the manager, then a legacy last-resort typeface. We
        // do NOT skip on `match_family_style("", _) == None` because the
        // empty-family lookup returns None on some hosts even when real
        // families exist, and skipping would make this probe vacuously green.
        let style = FontStyle::default();
        let mgr = FontMgr::default();
        let typeface = ["Helvetica", "Arial", "DejaVu Sans", "Liberation Sans", ""]
            .iter()
            .find_map(|fam| mgr.match_family_style(fam, style))
            .or_else(|| {
                let count = mgr.count_families();
                if count > 0 {
                    let name = mgr.family_name(0);
                    mgr.match_family_style(name.as_str(), style)
                } else {
                    None
                }
            })
            .or_else(|| mgr.legacy_make_typeface(None, style))
            .expect(
                "no platform typeface resolvable (host has zero system \
                 fonts); cannot exercise AA-glyph swizzle probe",
            );

        {
            let canvas = surface.canvas();
            // Light "paper" background — near white.
            canvas.clear(Color::from_argb(0xFF, 0xF0, 0xF0, 0xF0));

            // Large dark glyph with AA ON. Anti-aliased coverage at the
            // glyph contour blends dark ink toward the light paper,
            // producing intermediate gray edge pixels.
            let font = Font::from_typeface(typeface, 72.0);
            let mut paint = Paint::default();
            paint.set_anti_alias(true);
            paint.set_color(Color::from_argb(0xFF, 0x10, 0x10, 0x10)); // near-black ink
                                                                       // "R" has curved + diagonal strokes → lots of AA edge.
            canvas.draw_str("R", Point::new(20.0, 76.0), &font, &paint);
        }

        // Run the PRESENT swizzle — the production path under test.
        let mut dst = vec![0u32; (w * h) as usize];
        let ok = surface_to_u32_slice(&mut surface, &mut dst);
        assert!(ok, "surface_to_u32_slice should succeed");

        // Classify each presented pixel by perceptual-ish luminance of the
        // 0x00RRGGBB value. A black-on-light-gray glyph yields ~gray edge
        // pixels (r≈g≈b), so a luminance band cleanly separates ink / mid /
        // paper. We additionally count pixels whose EVERY channel is in
        // [80,200] (the spec's mid-tone window) to prove genuine
        // intermediate channel values, not just an averaged-out luminance.
        let mut dark = 0usize; // ink:   lum < 80
        let mut mid = 0usize; // edge:  80 <= lum <= 200
        let mut light = 0usize; // paper: lum > 200
        let mut mid_all_channels = 0usize;
        for &px in &dst {
            let r = (px >> 16) & 0xFF;
            let g = (px >> 8) & 0xFF;
            let b = px & 0xFF;
            // Integer Rec.601-ish luminance.
            let lum = (r * 54 + g * 183 + b * 19) >> 8;
            if lum < 80 {
                dark += 1;
            } else if lum <= 200 {
                mid += 1;
            } else {
                light += 1;
            }
            let in_band = |c: u32| (80..=200).contains(&c);
            if in_band(r) && in_band(g) && in_band(b) {
                mid_all_channels += 1;
            }
        }

        eprintln!(
            "[aa-midtone histogram] dark={dark} mid={mid} light={light} \
             mid_all_channels={mid_all_channels}"
        );

        // All three populations must be present: paper (bg survived), ink
        // (fg survived), and the AA mid-tone gradient (the thing this probe
        // exists for).
        assert!(
            light > 0,
            "no light/paper pixels survived the swizzle (bg lost): \
             dark={dark} mid={mid} light={light}"
        );
        assert!(
            dark > 0,
            "no dark/ink pixels survived the swizzle (glyph fg lost): \
             dark={dark} mid={mid} light={light}"
        );
        assert!(
            mid > 0,
            "AA gradient COLLAPSED through the present swizzle: zero \
             mid-tone (80<=lum<=200) edge pixels in the presented buffer. \
             A 1-bit black/white collapse or alpha-driven loss leaves only \
             ink+paper. dark={dark} mid={mid} light={light}"
        );
        assert!(
            mid_all_channels > 0,
            "no presented pixel has ALL THREE channels in [80,200]; the \
             AA edge mid-tones did not survive the (r<<16)|(g<<8)|b swizzle. \
             dark={dark} mid={mid} light={light} mid_all_channels={mid_all_channels}"
        );
    }

    // ====================================================================
    // CHARACTERIZATION WITNESS — partial-repaint on-screen "black backdrop"
    // root cause: the present-swizzle ALPHA-DROP divergence.
    //
    // BANNER (read this before changing the asserts):
    //
    //   * This test is GREEN at HEAD and is INTENDED to stay GREEN. It is a
    //     *characterization* witness, NOT an AP#15 intentional-RED witness.
    //     It pins the EXACT, currently-shipping behavior that is the
    //     load-bearing root cause of the live on-screen "everything is
    //     black" bug under partial repaint (the v0.1 default; gate
    //     `openapp_paint::partial_repaint_engaged()` = `damage.rs:84`,
    //     `unwrap_or(true)`).
    //
    //   * WHY GREEN-not-RED here. `surface_to_u32_slice` is behaving exactly
    //     as its doc-comment promises ("Alpha is discarded", blit.rs:37):
    //     a `0x00RRGGBB` softbuffer slice has no alpha channel, so there is
    //     nothing this swizzle *could* do with a transparent pixel except
    //     emit its RGB (which for a zero-initialised raster surface is
    //     `0,0,0` = opaque black at present). The DEFECT is not in this
    //     function in isolation — it is the COMPOSITION of three shipping
    //     facts, only one of which lives here:
    //       (1) the whole-canvas clear is SUPPRESSED under
    //           partial-repaint-engaged (`painter.rs:898-916`,
    //           `if !partial_repaint { canvas.clear(..) }`), deferred to
    //           `Runtime::paint`'s `clear_active_clip` which fires UNDER the
    //           damage clip (`runtime.rs:6108-6118` -> `painter.rs:1605`),
    //           so any region never inside a damage rect on a fresh /
    //           just-reallocated surface is NEVER cleared;
    //       (2) `surfaces::raster` zero-initialises = `(0,0,0,0)` premul
    //           transparent black (`surface.rs:90`);
    //       (3) THIS swizzle maps `(0,0,0,0)` -> `0x000000`, which softbuffer
    //           presents as OPAQUE black on the no-alpha XRGB CALayer.
    //     Fixing the framework will most likely change site (1) (clear the
    //     fresh surface / first frame), NOT this swizzle. So this test is
    //     deliberately written to KEEP PASSING after the fix: it pins the
    //     present-contract semantics (transparent surface bytes -> visible
    //     black; the swizzle differs from the PNG sink ONLY by alpha) so
    //     that any future change to the swizzle's color math is caught,
    //     while the *bug* is corrected upstream where the surface is cleared.
    //
    //   * WHY this matters / what divergence it explains. The OFFSCREEN
    //     frame-dump (`OPENAPP_DUMP_FRAME`) reads the SAME surface via
    //     `surface.image_snapshot().encode(PNG)` (`painter.rs:762`), and PNG
    //     RETAINS the alpha channel — so a never-cleared region dumps as
    //     transparent and composites over the viewer's white page = looks
    //     "correct". The ON-SCREEN present reads via THIS swizzle, drops
    //     alpha, and the same region shows as opaque black. The negative
    //     assertion below proves the two sinks diverge ONLY by alpha — which
    //     is precisely why the offscreen dump passed the Entry-19 visual
    //     smoke while the live window is black.
    //
    // HEADLESS FEASIBILITY: fully headless. This is a pure raster-surface +
    // byte-buffer test; no GPU, no window, no softbuffer. The genuinely
    // NOT-headless layer (the live softbuffer CoreGraphics CALayer present
    // and whether macOS aliases its back-buffer) is documented as a
    // remaining integration gate in the run report and is NOT faked here.
    // ====================================================================

    /// Pins the ALPHA-DROP present divergence that is the load-bearing root
    /// cause of the partial-repaint on-screen black backdrop.
    ///
    /// Constructs a raster surface that mimics a partial-repaint frame on a
    /// fresh surface: a sub-rect is left at the zero-initialised
    /// `(0,0,0,0)` transparent-black value (the region the deferred,
    /// damage-clipped `clear_active_clip` never touched), and the remainder
    /// is cleared to an OPAQUE background (the region a damage clip + clear
    /// did cover). It then asserts:
    ///
    ///   (A) the never-cleared transparent region swizzles to the u32
    ///       `0x000000` = OPAQUE BLACK at present — i.e. an un-cleared region
    ///       becomes *visible black* once it reaches the no-alpha softbuffer
    ///       slice;
    ///   (B) the opaque-cleared region swizzles to the background u32;
    ///   (C) (the negative / two-sinks-diverge proof) the SAME surface read
    ///       via `read_pixels` into a canonical RGBA8 buffer KEEPS `alpha==0`
    ///       on the transparent region and `rgb==0` there too — so the PNG /
    ///       offscreen-snapshot sink and the present-swizzle sink produce
    ///       IDENTICAL RGB and differ ONLY in that the swizzle has no alpha
    ///       to carry. That alpha is the entire difference between "offscreen
    ///       dump looks correct" and "on-screen window is black".
    #[test]
    fn transparent_surface_region_swizzles_to_opaque_black_present() {
        // 8x8 so we have a clean interior sub-rect plus a cleared border.
        let w = 8i32;
        let h = 8i32;
        let info = ImageInfo::new_n32_premul((w, h), None);
        let mut surface = surfaces::raster(&info, None, None).expect("alloc");

        // The canonical light-mode background (#F5F5F7), OPAQUE. This is the
        // color a real frame's `clear_active_clip` would fill under the
        // damage clip. Using a non-grey, non-black bg makes the swizzle's
        // channel placement load-bearing (a channel-swap bug would shift it).
        let bg_r = 0xF5u8;
        let bg_g = 0xF5u8;
        let bg_b = 0xF7u8;
        let bg_u32 = ((bg_r as u32) << 16) | ((bg_g as u32) << 8) | (bg_b as u32);

        // Region split: a 4x4 interior rect [x in 2..6, y in 2..6] stays at
        // the zero-init `(0,0,0,0)` (the "never-cleared damage-miss"
        // region); everything else gets the opaque bg.
        let trans_x = 2i32..6i32;
        let trans_y = 2i32..6i32;
        let is_transparent = |x: i32, y: i32| trans_x.contains(&x) && trans_y.contains(&y);

        {
            let canvas = surface.canvas();
            // Step 1: confirm zero-init. We do NOT clear the whole canvas —
            // a fresh `surfaces::raster` is already `(0,0,0,0)`. Then we
            // clear ONLY the bg region by painting opaque rects around the
            // transparent interior (top / bottom / left / right bands),
            // exactly the way a damage-clipped clear leaves a hole. Using
            // `BlendMode::Src` so we WRITE the bg verbatim (incl. its opaque
            // alpha) rather than compositing over the transparent base.
            let mut paint = Paint::new(
                Color4f {
                    r: (bg_r as f32) / 255.0,
                    g: (bg_g as f32) / 255.0,
                    b: (bg_b as f32) / 255.0,
                    a: 1.0,
                },
                None,
            );
            paint.set_blend_mode(skia_safe::BlendMode::Src);
            paint.set_anti_alias(false);
            use skia_safe::Rect;
            // top band  y:0..2
            canvas.draw_rect(Rect::from_ltrb(0.0, 0.0, 8.0, 2.0), &paint);
            // bottom band y:6..8
            canvas.draw_rect(Rect::from_ltrb(0.0, 6.0, 8.0, 8.0), &paint);
            // left band  x:0..2 (rows 2..6)
            canvas.draw_rect(Rect::from_ltrb(0.0, 2.0, 2.0, 6.0), &paint);
            // right band x:6..8 (rows 2..6)
            canvas.draw_rect(Rect::from_ltrb(6.0, 2.0, 8.0, 6.0), &paint);
        }

        // --- Sink 1: the PRESENT swizzle (the on-screen path). ---
        let mut present = vec![0xDEAD_BEEFu32; (w * h) as usize];
        let ok = surface_to_u32_slice(&mut surface, &mut present);
        assert!(ok, "surface_to_u32_slice should succeed");

        // --- Sink 2: the canonical RGBA8 readback (the PNG / offscreen
        //     `image_snapshot` path keeps this alpha). Premul, same
        //     ImageInfo the dump + golden path uses. ---
        let row_bytes = (w as usize) * 4;
        let mut rgba = vec![0u8; (h as usize) * row_bytes];
        let canonical = ImageInfo::new((w, h), ColorType::RGBA8888, AlphaType::Premul, None);
        let read_ok = surface.read_pixels(&canonical, &mut rgba, row_bytes, (0, 0));
        assert!(read_ok, "read_pixels (PNG/offscreen sink) should succeed");

        // Walk every pixel and assert per-region behavior across BOTH sinks.
        let mut saw_transparent = 0usize;
        let mut saw_bg = 0usize;
        for y in 0..h {
            for x in 0..w {
                let i = (y * w + x) as usize;
                let px = present[i];
                let rgba_off = i * 4;
                let (sr, sg, sb, sa) = (
                    rgba[rgba_off],
                    rgba[rgba_off + 1],
                    rgba[rgba_off + 2],
                    rgba[rgba_off + 3],
                );

                if is_transparent(x, y) {
                    saw_transparent += 1;
                    // (A) PRESENT sink: transparent black -> 0x000000.
                    // This is the BUG made visible: a never-cleared region
                    // presents as OPAQUE BLACK.
                    assert_eq!(
                        px, 0x0000_0000,
                        "({x},{y}) never-cleared region must swizzle to \
                         opaque-black 0x000000 at present (the on-screen \
                         black backdrop). got {px:#010x}"
                    );
                    // (C) NEGATIVE / two-sinks-diverge: the SAME pixel in
                    // the PNG/offscreen sink keeps alpha==0 (and rgb==0).
                    // RGB is IDENTICAL to the present sink; alpha is the
                    // ONLY difference. That alpha is exactly what lets the
                    // offscreen dump composite-over-white (look correct)
                    // while the on-screen present shows black.
                    assert_eq!(
                        sa, 0,
                        "({x},{y}) PNG/offscreen sink must retain alpha==0 \
                         on the never-cleared region (this is why the \
                         offscreen dump renders correct while on-screen is \
                         black); got alpha={sa}"
                    );
                    assert_eq!(
                        (sr, sg, sb),
                        (0, 0, 0),
                        "({x},{y}) transparent-black RGB must be (0,0,0) in \
                         the PNG sink too — proving the two sinks share RGB \
                         and diverge ONLY by the dropped alpha; got \
                         ({sr},{sg},{sb})"
                    );
                    // Make the divergence explicit and self-documenting:
                    // present RGB (top 24 bits) == PNG RGB, and the present
                    // value carries NO alpha to distinguish transparent.
                    let present_rgb = px & 0x00FF_FFFF;
                    let png_rgb = ((sr as u32) << 16) | ((sg as u32) << 8) | (sb as u32);
                    assert_eq!(
                        present_rgb, png_rgb,
                        "({x},{y}) the two sinks must agree on RGB; the only \
                         lost information is alpha"
                    );
                } else {
                    saw_bg += 1;
                    // (B) cleared region: swizzles to the opaque bg u32.
                    assert_eq!(
                        px, bg_u32,
                        "({x},{y}) opaque-cleared bg region must swizzle to \
                         the bg color {bg_u32:#010x}; got {px:#010x}"
                    );
                    // And the PNG sink shows the SAME opaque bg — both sinks
                    // agree wherever the surface was actually cleared. (This
                    // is why opaque widget fills + the cleared bg survive,
                    // and only the never-cleared region goes black.)
                    assert_eq!(
                        sa, 0xFF,
                        "({x},{y}) cleared bg must be opaque (alpha 0xFF) in \
                         the PNG sink; got alpha={sa}"
                    );
                    assert_eq!(
                        (sr, sg, sb),
                        (bg_r, bg_g, bg_b),
                        "({x},{y}) cleared bg RGB mismatch in PNG sink"
                    );
                }
            }
        }

        // Anti-vacuity: both populations must actually be present, or the
        // region split silently collapsed and the asserts proved nothing.
        assert_eq!(
            saw_transparent, 16,
            "expected exactly the 4x4 transparent interior; the region \
             split is wrong (got {saw_transparent})"
        );
        assert_eq!(
            saw_bg,
            (w * h) as usize - 16,
            "expected the rest of the surface as opaque bg; the region \
             split is wrong (got {saw_bg})"
        );

        // FINAL, single-line restatement of the load-bearing fact this
        // witness exists to pin: a transparent-black surface pixel and a
        // black-but-opaque surface pixel are INDISTINGUISHABLE after the
        // present swizzle — both are 0x000000 — so a never-cleared region
        // is presented identically to deliberately-painted black. The fix
        // belongs upstream (clear the fresh surface), and this witness keeps
        // the present-contract honest while that fix lands.
        let opaque_black_painted = {
            // Sanity: an explicitly opaque-black pixel also -> 0x000000,
            // confirming present cannot tell the two apart.
            let mut s2 = surfaces::raster(&info, None, None).expect("alloc");
            s2.canvas()
                .clear(skia_safe::Color::from_argb(0xFF, 0, 0, 0));
            let mut d2 = vec![0xDEAD_BEEFu32; (w * h) as usize];
            assert!(surface_to_u32_slice(&mut s2, &mut d2));
            d2[0]
        };
        assert_eq!(
            opaque_black_painted, 0x0000_0000,
            "an explicitly OPAQUE black surface also presents as 0x000000 — \
             confirming present cannot distinguish it from the never-cleared \
             transparent-black region"
        );
    }
}
