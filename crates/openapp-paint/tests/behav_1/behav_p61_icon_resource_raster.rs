//! BEHAVIORAL witness — Phase 6.1 C1a (card p61-11): the `Icon` resource
//! genuinely (1) rasterizes resolution-INDEPENDENTLY (device pixels double from
//! scale 1.0 → 2.0) and (2) treats `.tint(Color)` as a monochrome alpha-mask
//! (fills render in the tint colour when tinted; authored colours pass through
//! when untinted). This is the band-aid-immune downstream observable named in
//! `docs/build/phase6.1-AppPrimitives/p61-11-icon-resource-usvg-skia.md`
//! § Acceptance gate (and the INDEX behavioral-witness table) — a REAL pixel
//! buffer read back from the production cached-rasterize path, NOT a return
//! value or trace proxy.
//!
//! # Why this is band-aid-immune
//!
//! Every assertion reads raw canonical RGBA8 bytes
//! ([`openapp_paint::Icon::rasterize_to_rgba_for_test`], which drives the REAL
//! per-`(size, scale_factor, tint)` cache + the REAL `usvg::Tree`→
//! `skia_safe::Path` walker and reads the cached image back). A stub that
//! "returns true" or records "a draw happened" cannot satisfy it: the pixel
//! coverage must actually scale with `scale_factor`, and the channel values
//! must actually change with the tint.
//!
//! # AP#18 revert-replay (the wiring is load-bearing — verified by a scratch
//! revert + rerun before commit, then restored)
//!
//!   (a) Delete `src/icon.rs` / the `pub use icon::{…}` re-export → all six
//!       source-presence guards re-RED (the surface is gone) AND this file
//!       fails to compile (the type is absent).
//!   (b) Revert the per-`(size, scale_factor)` rasterize to a parse-time baked
//!       single bitmap (ignore `scale_factor` in `render_to_canvas`) → the
//!       scale-1.0 and scale-2.0 buffers carry the SAME device-pixel extent →
//!       [`resolution_independent_pixels_double_with_scale`] re-REDs.
//!   (c) Revert the tint mask (always render authored paints, ignore
//!       `self.tint`) → the tinted buffer no longer carries RED where fills
//!       were → [`tint_renders_monochrome_mask_untinted_preserves_authored`]
//!       re-REDs.
//!
//! GREEN ⇔ the surface is present AND pixels double with scale AND tint masks.
//!
//! # Registry
//!
//! `docs/build/phase6.1-AppPrimitives/INDEX.md` (behavioral-witness table, card
//! p61-11). Runs with `--features skia` (the dev-dependency self-ref pins
//! `__test-support`, exposing the `rasterize_to_rgba_for_test` readback).

#![forbid(unsafe_code)]

use openapp_paint::{Color, Icon};

/// A single solid-green filled rectangle covering most of a 100×100 viewBox.
/// A known shape with a known authored fill colour (`#00C800` → green channel
/// high, red channel zero) so the tint-mask assertion is unambiguous.
const GREEN_RECT_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100" viewBox="0 0 100 100">
  <rect x="10" y="10" width="80" height="80" fill="#00C800"/>
</svg>"##;

/// Count pixels whose alpha channel is non-zero (canonical RGBA8 readback:
/// `[R, G, B, A]` per pixel, Unpremul). The surface is cleared transparent, so
/// a non-zero alpha is exactly a pixel the icon actually covered.
fn non_transparent_count(rgba: &[u8]) -> usize {
    rgba.chunks_exact(4).filter(|px| px[3] != 0).count()
}

/// The bounding box (min_x, min_y, max_x, max_y) of non-transparent pixels in a
/// `width`×`height` canonical RGBA8 buffer, or `None` if fully transparent.
fn covered_bbox(rgba: &[u8], width: u32, height: u32) -> Option<(u32, u32, u32, u32)> {
    let mut min_x = u32::MAX;
    let mut min_y = u32::MAX;
    let mut max_x = 0u32;
    let mut max_y = 0u32;
    let mut any = false;
    for y in 0..height {
        for x in 0..width {
            let i = ((y * width + x) as usize) * 4;
            if rgba[i + 3] != 0 {
                any = true;
                min_x = min_x.min(x);
                min_y = min_y.min(y);
                max_x = max_x.max(x);
                max_y = max_y.max(y);
            }
        }
    }
    any.then_some((min_x, min_y, max_x, max_y))
}

/// (1) Resolution-independence: the SAME retained vector, asked at
/// `scale_factor = 1.0` vs `2.0`, must emit ~2× linear / ~4× area device
/// coverage — proving the vector is rasterized per-scale, not baked once.
#[test]
fn resolution_independent_pixels_double_with_scale() {
    let icon = Icon::template(GREEN_RECT_SVG).expect("parse green-rect SVG");

    // Logical size 50×50 points; device buffer = 50 px @1.0, 100 px @2.0.
    let (w1, h1, rgba1) = icon
        .rasterize_to_rgba_for_test(50.0, 50.0, 1.0)
        .expect("rasterize @1.0");
    let (w2, h2, rgba2) = icon
        .rasterize_to_rgba_for_test(50.0, 50.0, 2.0)
        .expect("rasterize @2.0");

    // Device buffer dimensions themselves double — the resolution-independence
    // contract at the surface level.
    assert_eq!((w1, h1), (50, 50), "scale 1.0 device buffer = 50×50");
    assert_eq!((w2, h2), (100, 100), "scale 2.0 device buffer = 100×100");

    let n1 = non_transparent_count(&rgba1);
    let n2 = non_transparent_count(&rgba2);
    assert!(n1 > 0, "scale 1.0 must cover some pixels (got {n1})");
    assert!(n2 > 0, "scale 2.0 must cover some pixels (got {n2})");

    // AREA ~4× (a baked single bitmap would NOT scale — it would carry the
    // SAME extent at both scales). Allow a tolerance band for anti-aliased
    // edges; the ratio must be unmistakably ~4 (centered, generous band).
    let area_ratio = n2 as f64 / n1 as f64;
    assert!(
        (3.4..=4.6).contains(&area_ratio),
        "resolution-independence: scale-2.0 covered area must be ~4× scale-1.0 \
         (a per-scale raster, NOT a baked bitmap). n1={n1}, n2={n2}, ratio={area_ratio:.3}"
    );

    // The covered bounding box's LINEAR extent must ~double, and land at the
    // EXPECTED device coordinates that double between scales (the rect is at
    // 10..90 of a 100-unit viewBox → 10%..90% of each device extent).
    let (lx1, ty1, rx1, by1) = covered_bbox(&rgba1, w1, h1).expect("bbox @1.0");
    let (lx2, ty2, rx2, by2) = covered_bbox(&rgba2, w2, h2).expect("bbox @2.0");
    let lin1 = (rx1 - lx1) as f64;
    let lin2 = (rx2 - lx2) as f64;
    let lin_ratio = lin2 / lin1;
    assert!(
        (1.7..=2.3).contains(&lin_ratio),
        "resolution-independence: covered linear extent must ~double 1.0→2.0 \
         (lin1={lin1}, lin2={lin2}, ratio={lin_ratio:.3})"
    );
    // The shape's left/top device origin doubles too (10% of 50 ≈ 5; of 100 ≈ 10).
    assert!(
        (lx2 as i64 - 2 * lx1 as i64).abs() <= 2,
        "scale-2.0 left edge must be ~2× scale-1.0 (lx1={lx1}, lx2={lx2})"
    );
    assert!(
        (ty2 as i64 - 2 * ty1 as i64).abs() <= 2,
        "scale-2.0 top edge must be ~2× scale-1.0 (ty1={ty1}, ty2={ty2})"
    );
    let _ = (by1, by2);
}

/// (2) Tint = monochrome alpha-mask. Tinted RED → covered pixels carry a RED
/// channel where the SVG had fills (the authored green is replaced). The SAME
/// svg WITHOUT `.tint` → covered pixels preserve the authored GREEN (NOT red).
#[test]
fn tint_renders_monochrome_mask_untinted_preserves_authored() {
    // --- Untinted: authored green must be PRESERVED (not red). ---
    let untinted = Icon::template(GREEN_RECT_SVG).expect("parse (untinted)");
    let (uw, uh, u_rgba) = untinted
        .rasterize_to_rgba_for_test(50.0, 50.0, 1.0)
        .expect("rasterize untinted");

    // Sample the centre pixel (deep inside the filled rect, away from AA edges).
    let centre = (((uh / 2) * uw + uw / 2) as usize) * 4;
    let (ur, ug, ub, ua) = (
        u_rgba[centre],
        u_rgba[centre + 1],
        u_rgba[centre + 2],
        u_rgba[centre + 3],
    );
    assert!(ua > 0, "untinted centre must be opaque (a={ua})");
    assert!(
        ug > 120 && ur < 80,
        "untinted: the authored GREEN fill must be preserved (NOT masked) — \
         centre rgba=({ur},{ug},{ub},{ua}); expected green-dominant"
    );

    // --- Tinted RED: fills must render in the tint colour (red), not green. ---
    let red = Color::rgb(0xFF, 0x00, 0x00);
    let tinted = Icon::template(GREEN_RECT_SVG)
        .expect("parse (tinted)")
        .tint(red);
    let (tw, th, t_rgba) = tinted
        .rasterize_to_rgba_for_test(50.0, 50.0, 1.0)
        .expect("rasterize tinted");

    let tcentre = (((th / 2) * tw + tw / 2) as usize) * 4;
    let (tr, tg, tb, ta) = (
        t_rgba[tcentre],
        t_rgba[tcentre + 1],
        t_rgba[tcentre + 2],
        t_rgba[tcentre + 3],
    );
    assert!(ta > 0, "tinted centre must be opaque (a={ta})");
    assert!(
        tr > 200 && tg < 60,
        "tint mask: the fill must render in the tint RED where the SVG had fills \
         (authored green replaced) — centre rgba=({tr},{tg},{tb},{ta}); expected red-dominant"
    );

    // The tint did not merely add red on top: the green that was authored must
    // be GONE in the masked render (the channel actually swapped, not blended).
    assert!(
        tg + 30 < ug,
        "tint mask: the authored green channel must drop under the mask \
         (untinted g={ug}, tinted g={tg})"
    );
}
