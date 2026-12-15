//! Metal swap-chain geometry SSOT — the logical→physical recompute helpers.
//!
//! The Metal GPU backend is the default on macOS. This module owns the ONE
//! crate-root logical→physical recompute the Metal swap chain consumes — the
//! single shared copy, so the computation is never duplicated.
//! It is **feature-agnostic pure arithmetic** — no skia, no GPU,
//! no `metal-rs`, no `CAMetalLayer` — so it builds + runs on every target,
//! including non-macOS CI (the same posture as the [`crate::snap`] helpers).
//!
//! # The one SSOT
//!
//! [`metal_drawable_dims`] computes the `CAMetalLayer.drawableSize` (physical
//! px) from a window's LOGICAL [`Size`] and its backing `scale_factor`, using
//! `round(logical * scale)` per axis — the SAME convention winit's
//! `LogicalSize::to_physical` obeys, so the Metal `drawableSize` stays
//! byte-identical to the `PhysicalSize<u32>` the softbuffer fallback consumes
//! for an identical window (no 1px backend mismatch / black seam between the two
//! paths).
//!
//! Two call sites consume this ONE helper:
//!   - the resize arm in
//!     `OpenAppHandler::resize` recomputes `drawableSize` on `WindowEvent::Resized`.
//!   - the scale-factor handoff arm recomputes `drawableSize` +
//!     `contentsScale` on a `1×↔2×` display drag (with the sibling
//!     `metal_contents_scale` helper here).
//!
//! It is re-exported at the crate root from `lib.rs` (the `snap_*` pattern) so
//! both the painter and the platform layer name ONE copy of the math as
//! `openapp_paint::metal_drawable_dims`.
//!
//! **DISTINCT** from the per-window
//! `MetalWindowSurface::recompute_drawable_size(physical_px: (u32, u32), scale:
//! f64)` physical-passthrough helper (openapp-platform): that takes
//! ALREADY-physical px in and passes them through (only `contentsScale` consumes
//! `scale`); it is a genuinely separate contract, NOT this logical→physical
//! SSOT.
//!
//! # The canonical degenerate contract
//!
//! [`metal_drawable_dims`] ALWAYS returns a presentable drawable `≥ (1, 1)` —
//! per axis `max(1, round(dim * scale))`. Any non-finite (`NaN`/`±Inf`) or `≤ 0`
//! factor, in EITHER a logical dimension OR the scale, floors THAT axis to **1**
//! — never wrapped through `as u32` (no garbage value), never `(0, 0)`. The
//! decision to SKIP *presenting* a zero-size window lives in the CALLER (the
//! platform layer, mirroring the softbuffer `NonZeroU32` present-skip at
//! `crates/openapp-platform/src/app.rs:941-948` and the raster `ensure`
//! `None`-on-0 at `crates/openapp-paint/src/skia/surface.rs:96`) — NOT in this
//! fn.

/// A LOGICAL-pixel width/height pair — the input to [`metal_drawable_dims`].
///
/// Both fields are `f64`. A window on a fractional-scale display reports
/// fractional logical extents (e.g. `{800.4, 600.6}`), which is exactly why the
/// logical→physical multiply must happen in float BEFORE the cast (truncating to
/// `u32` first would drop the `.4`/`.6`); and an `i32::MAX`-scale product cannot
/// be represented exactly in `f32` but can in `f64`, so the recompute carries
/// its inputs in `f64`.
///
/// This is the metal swap-chain SSOT's own logical-size type, distinct from the
/// `f32`-field [`openapp_geo::Size`] (which carries no constructor and would lose
/// precision before the physical multiply).
///
/// # Example
///
/// ```
/// use openapp_paint::{metal_drawable_dims, Size};
///
/// // An 800×600 logical window on a 2× retina display.
/// assert_eq!(metal_drawable_dims(Size::new(800.0, 600.0), 2.0), (1600, 1200));
/// ```
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Size {
    /// Horizontal extent, in LOGICAL pixels.
    pub width: f64,
    /// Vertical extent, in LOGICAL pixels.
    pub height: f64,
}

impl Size {
    /// Construct a logical-pixel [`Size`] from `f64` width/height components.
    #[inline]
    #[must_use]
    pub const fn new(width: f64, height: f64) -> Self {
        Self { width, height }
    }
}

/// The Skia surface dimension ceiling. `RasterSurface::ensure`
/// (`crates/openapp-paint/src/skia/surface.rs:113-114`) clamps a `u32` width or
/// height that does not fit in `i32` to `i32::MAX` via
/// `i32::try_from(width).unwrap_or(i32::MAX)`. The Metal recompute saturates at
/// the SAME ceiling so a pathological large resize hands BOTH backends an
/// identical, non-wrapping, non-panicking dimension.
const I32_MAX_AS_U32: u32 = i32::MAX as u32; // 2_147_483_647

/// Compute the Metal `CAMetalLayer.drawableSize` (physical pixels) from a
/// window's LOGICAL [`Size`] and its backing `scale_factor` — the ONE
/// logical→physical recompute SSOT (R2) the Metal swap chain consumes on
/// `WindowEvent::Resized` (E4) and on a scale-factor handoff (E6).
///
/// `round(logical * scale)` per axis (winit's `LogicalSize::to_physical`
/// convention — byte-identical to the `PhysicalSize<u32>` the softbuffer path
/// consumes for the same window, so the Metal drawable never drifts a pixel off
/// the fallback).
///
/// # Degenerate inputs (C-DEG)
///
/// ALWAYS returns a presentable drawable `≥ (1, 1)`. Per axis:
///   - **min-1 floor:** a degenerate `0`-dim input, a `NaN` product, a `-Inf`
///     product, or a `≤ 0` / sub-1 scale floors THAT axis to `1` — never
///     `(0, 0)`, never a wrapping `as u32`. (The caller skips *presenting* a
///     zero-size window, mirroring `surface.rs:96` + the `app.rs:941-948`
///     `NonZeroU32` present-skip; this fn just guarantees a presentable extent.)
///   - **saturating ceiling:** a rounded product `>= i32::MAX as u32` — *and a
///     `+Inf` product* (a finite huge dim overflowing `f64` when scaled up;
///     unreachable via the resize hot path, defensive hardening) — saturates to
///     `i32::MAX as u32` (2_147_483_647), agreeing with `surface.rs:113`'s
///     `i32::try_from(..).unwrap_or(i32::MAX)` clamp so the downstream `i32`
///     skia surface path consumes it without a wrap or panic. A `+Inf` product is
///     NOT min-1-floored (that would non-monotonically collapse a huge dim to `1`
///     when scaled up).
#[inline]
#[must_use]
pub fn metal_drawable_dims(size: Size, scale_factor: f32) -> (u32, u32) {
    let recompute = |dim: f64| -> u32 {
        // Multiply in f64 (logical is f64, scale widened) so a large product
        // does not lose precision before the ceiling check (f32 cannot
        // represent every integer up to i32::MAX; f64 can). A 0-dim input
        // multiplies to 0 and is floored to 1 by the C-DEG min-1 clamp below —
        // never short-circuited to a 0 extent.
        let scaled = dim * (scale_factor as f64);
        let rounded = scaled.round();
        if rounded.is_nan() || rounded < 1.0 {
            // C-DEG min-1 floor: a NaN product (NaN scale/dim), `-Inf` (a sub-1
            // product, `-Inf < 1.0`), a negative product (≤ 0 scale or negative
            // dim), or a sub-1 product (incl. a 0-dim input) floors to 1 — NEVER
            // 0, NEVER a wrapping `as u32` garbage value. A `+Inf` product is NOT
            // floored here (it is `>= i32::MAX as f64`, so it falls through to the
            // SATURATE arm below): a finite huge dim must not collapse to 1 when
            // scaled up, which would break monotonicity-in-scale/dim. (+Inf is
            // unreachable via the resize hot path — defensive public-API hardening.)
            1
        } else if rounded >= I32_MAX_AS_U32 as f64 {
            // Saturating ceiling: agrees with `RasterSurface::ensure`'s
            // `i32::try_from(width).unwrap_or(i32::MAX)` clamp (surface.rs:113).
            I32_MAX_AS_U32
        } else {
            rounded as u32
        }
    };

    (recompute(size.width), recompute(size.height))
}

/// Compute the Metal `CAMetalLayer.contentsScale` (a `CGFloat == f64`) from a
/// window's backing `scale_factor` — the SSOT (R2) the Metal swap chain
/// consumes on a scale-factor handoff so the layer renders at the
/// correct DPI on the FIRST frame after a `1×↔2×` display drag.
///
/// This is the **identity map** of the backing scale factor widened to `f64`:
/// the layer's `contentsScale` IS the backing scale factor (`1.0` on a 1×
/// display, `2.0` on retina, `1.5`/`2.5` on a scaled "More Space" mode). The
/// E6 handoff bug shape is *forgetting to propagate the NEW backing scale here*
/// on a `ScaleFactorChanged`, which leaves the layer at the old DPI for one
/// frame (the user-perceptible "first frame at wrong DPI" transient).
///
/// The widen is `scale_factor as f64` — fractional backing scales are carried
/// EXACTLY (not rounded); a rounded `contentsScale` would render the layer at
/// the wrong DPI on a scaled-retina display.
///
/// Re-exported at the crate root from `lib.rs` (the `snap_*` pattern) alongside
/// [`metal_drawable_dims`] so the platform handoff arm names ONE copy of the
/// math as `openapp_paint::metal_contents_scale`. FEATURE-AGNOSTIC pure
/// arithmetic (no skia / GPU / metal-rs) — builds on every target.
///
/// # Example
///
/// ```
/// use openapp_paint::metal_contents_scale;
///
/// assert_eq!(metal_contents_scale(2.0), 2.0_f64); // 2× retina
/// assert_eq!(metal_contents_scale(1.0), 1.0_f64); // 1× external display
/// assert_eq!(metal_contents_scale(1.5), 1.5_f64); // scaled "More Space" mode
/// ```
#[inline]
#[must_use]
pub fn metal_contents_scale(scale_factor: f32) -> f64 {
    scale_factor as f64
}
