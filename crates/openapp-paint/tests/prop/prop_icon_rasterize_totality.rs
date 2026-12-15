//! PROPERTY (totality) — openapp-paint airtight FIX wave, card C-icon:
//! [`openapp_paint::Icon::rasterize`] (via the public `rasterized_image` /
//! `rasterize_to_rgba_for_test` entries) is TOTAL over arbitrary, hostile
//! `(width, height, scale_factor)` inputs: for any `f32` width/height/scale —
//! including `NaN`, `±Inf`, `0`, negatives, and denormals — and any tint, it
//! NEVER panics and EITHER returns `None` OR returns an image whose
//! `width()`/`height()` are each `>= 1`.
//!
//! WHY this matters: the device extent is `(w * scale).ceil().max(1.0) as u32`.
//! A non-finite or negative product must not produce a zero-or-negative surface
//! allocation, an `as u32` UB-adjacent cast surprise, or a Skia surface-alloc
//! panic — the walker must degrade to `None` or a valid `>= 1 x >= 1` raster.
//! The `.max(1.0)` floor + the `surfaces::raster(...)?` early-return are the
//! load-bearing guards; this property pins them across the whole hostile band.
//!
//! Band-aid-immune: it drives the REAL cached rasterize path (the same code the
//! display widget calls), not a flag. Runs with `--features __test-support`.

#![forbid(unsafe_code)]

use openapp_paint::{Color, Icon};
use proptest::prelude::*;

/// A minimal real icon (one filled rect) so the walker has actual geometry to
/// rasterize — the totality guarantee must hold for a NON-trivial tree, not
/// just an empty one.
const RECT_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100" viewBox="0 0 100 100"><rect x="10" y="10" width="80" height="80" fill="#00C800"/></svg>"##;

/// An f32 strategy spanning the hostile band: normal magnitudes plus the
/// pathological constants (NaN, ±Inf, 0, negatives, denormals, extremes).
fn hostile_f32() -> impl Strategy<Value = f32> {
    prop_oneof![
        Just(f32::NAN),
        Just(f32::INFINITY),
        Just(f32::NEG_INFINITY),
        Just(0.0f32),
        Just(-0.0f32),
        Just(1.0f32),
        Just(-1.0f32),
        Just(f32::MIN_POSITIVE),       // smallest normal
        Just(f32::MIN_POSITIVE / 2.0), // a denormal
        Just(f32::MAX),
        Just(f32::MIN),
        -1.0e9f32..1.0e9f32,
        -4.0f32..4096.0f32,
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(2048))]

    /// Totality over the untinted path: the device readback (the same cached
    /// rasterize the public `rasterized_image` wraps) is None or `>= 1 x >= 1`.
    #[test]
    fn rasterize_never_panics_and_is_well_formed(
        w in hostile_f32(),
        h in hostile_f32(),
        scale in hostile_f32(),
    ) {
        let icon = Icon::template(RECT_SVG).expect("parse rect SVG");
        // Must not panic. Either None, or a device buffer with both dims >= 1.
        if let Some((dw, dh, rgba)) = icon.rasterize_to_rgba_for_test(w, h, scale) {
            prop_assert!(
                dw >= 1 && dh >= 1,
                "device extent must be at least 1x1 (got {dw}x{dh}) for (w={w}, h={h}, scale={scale})",
            );
            prop_assert_eq!(
                rgba.len(),
                (dw as usize) * (dh as usize) * 4,
                "readback buffer must be exactly dw*dh*4 bytes"
            );
        }
        // The public widget-facing wrapper must likewise never panic.
        let _ = icon.rasterized_image(w, h, scale);
    }

    /// Totality over the tinted (mask) path — a different `resolved_color`
    /// branch, same allocation guards.
    #[test]
    fn rasterize_tinted_never_panics_and_is_well_formed(
        w in hostile_f32(),
        h in hostile_f32(),
        scale in hostile_f32(),
        tr in any::<u8>(),
        tg in any::<u8>(),
        tb in any::<u8>(),
        ta in any::<u8>(),
    ) {
        let icon = Icon::template(RECT_SVG)
            .expect("parse rect SVG")
            .tint(Color::rgba(tr, tg, tb, ta));
        if let Some((dw, dh, rgba)) = icon.rasterize_to_rgba_for_test(w, h, scale) {
            prop_assert!(dw >= 1 && dh >= 1, "device extent must be >= 1x1 (got {dw}x{dh})");
            prop_assert_eq!(
                rgba.len(),
                (dw as usize) * (dh as usize) * 4,
                "readback buffer must be exactly dw*dh*4 bytes"
            );
        }
    }
}
