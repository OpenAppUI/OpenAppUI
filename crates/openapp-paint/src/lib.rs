//! Paint abstraction, owned local paragraph commands and renderer backends.
//!
//! This crate ships the abstract trait surface plus the reference
//! Skia raster backend behind the `skia` feature flag. The font
//! cache is `pub(crate)` and consumed internally by the Skia
//! backend; the golden-image harness is gated behind
//! `feature = "__test-support"`. The paint cache
//! is `pub(crate)` — only the
//! [`PaintCacheConfig`] newtype + [`PaintCacheKey`] opaque key reach the
//! public surface; the cache mechanism itself is owned by
//! `SkiaPainter` (the `skia` feature) and any future `Painter` impl.
//!
//! Foreign-type discipline: the qualified construction-only
//! `ParagraphRecorder::native_text` input uses an OpenApp-owned sealed trait
//! implemented only for known shaped text. No public
//! live painter operation returns a native canvas. Test-support interoperability
//! is gated and is not a production drawing door.

#![deny(missing_docs)]
#![deny(unsafe_op_in_unsafe_fn)]
// `openapp-paint` is a forbid-unsafe crate on every build that does NOT enable
// a GPU backend. Under `gpu-metal` the only unsafe is the wgpu compositor's
// (`compositor/gpu.rs` and the modules it includes: the native surface from a
// raw window handle, and Graphite recorders moved to worker threads). There is
// no safe alternative for the window-handle bridge. We therefore RELAX
// `forbid` → `deny` ONLY under a GPU backend (so the documented blocks
// compile), and keep the strict `forbid(unsafe_code)` for every other
// configuration — the default build and every consumer that does not opt into
// a GPU backend stays forbid-unsafe.
// Windows' `gpu-vulkan` and Linux's `wgpu-graphite` share the compositor's
// window-surface bridge with macOS, so they get it too, and nothing else does.
#![cfg_attr(
    not(any(
        feature = "gpu-metal",
        feature = "gpu-vulkan",
        feature = "wgpu-graphite"
    )),
    forbid(unsafe_code)
)]
#![cfg_attr(
    any(
        feature = "gpu-metal",
        feature = "gpu-vulkan",
        feature = "wgpu-graphite"
    ),
    deny(unsafe_code)
)]
#![cfg_attr(docsrs, feature(doc_cfg))]

pub use cache::PaintCacheConfig;
pub use cache::PaintCacheKey;
pub use cache::TextKind;

// `PaintCache` and `ParagraphKey` stay `pub(crate)` per ARCH §7.3 sketch
// — they are an implementation detail of `SkiaPainter`.
pub use color::{Color, ColorParseError};

pub use composition_style::{BackdropMaterial, CompositionIsolation};
mod asset;
pub use asset::{AppAsset, AppAssetError};

mod composition_style;
/// Physical-page vector PDF encoding and fallible stream output.
pub mod pdf;
#[cfg(any(feature = "pdf", test))]
mod pdf_checked_writer;
pub use color_util::{solid_of, with_opacity};

// Phase 6.3 (p63-06) — HSV<->RGB conversion as inherent methods on `Color`
// (`from_hsv` + `hue`/`saturation`/`value`). The methods belong to the already
// re-exported `Color`, so this glob re-exports no free symbols today; it declares
// the new module's surface at the crate root alongside `Color` so the conversion
// is reachable on the public `openapp_paint::Color` path the `ColorPicker` widget
// (p63-07) and the umbrella crate consume.
//
// `color_convert` exposes only an `impl Color { … }` block (no free items), so
// this glob re-exports nothing today and `unused_imports` flags it — the
// crate-root declaration is intentional (it pins the new module onto the public
// surface alongside `Color`), so the lint is allowed here.
#[allow(unused_imports)]
pub use color_convert::*;

pub use damage::{
    partial_repaint_engaged, DamageSet, CAPACITY as DAMAGE_SET_CAPACITY, FULL_REPAINT_THRESHOLD,
};

// C1 (runtime-effect fill) — the Skia-free `EffectParams` value type for the
// `Painter::fill_rect_effect` op, re-exported at the crate root (mirroring the
// for the disk-treemap cushion-shading consumer.
pub use effect::EffectParams;

// C1 — the compile-once runtime-effect shader cache + its opaque source key,
// re-exported alongside `GradientCache` / `GradientKey` (its precedent sibling)
// so the resource-budgets ledger + the ship-gate can name them.
pub use effect_cache::{EffectCache, EffectKey};

pub use error::PaintError;
// crate root (mirroring the `Color` / `Shadow` re-exports) so the type is

pub use gradient_cache::{GradientCache, GradientKey};

// GAPS G73 — the rasterized-drop-shadow cache + its opaque key, re-exported
// alongside `GradientCache` / `GradientKey` (its precedent sibling) so the
// resource-budgets ledger + the ship-gates can name them. `skia`-only (the
// entry payload is a `skia_safe::Image`).
#[cfg(feature = "skia")]
pub use shadow_cache::{ShadowCache, ShadowKey, ShadowRaster};

// Phase 6.1 C1a (p61-11, DECISIONS §D-C1) — the `Icon` vector resource +
// `IconError`, sibling to `ImageSource` (lines below). Mirrors the
// `pub use image_source::{ImageDecodeError, ImageSource};` crate-root re-export
// shape; the render walker lives in `icon.rs` because the opaque `Path` type
// forces the SVG→Skia path-build inside this crate.
pub use font::Font;

pub use glyph_paint::GlyphPaint;

// openapp-text reaches the Skia font handles through `__private` below.
pub use icon::{Icon, IconError, IconInk, IconRendering};

pub use directional_image::draw_image_maybe_mirrored;
pub use image::Image;

// P4.5 diagnostic foundation — `ImageSource` + `ImageDecodeError` ship
// as the widget-facing source enum + decode-error type per
// `docs/WIDGETS.md` §20 + PLAN §7.1 #15. The decode bodies + the
// `ImageCache` LRU live in the P4.5 main maker's commit; this crate's
// re-exports pin only the type surface so the AP#10 closure structural
// witness compiles.
pub use image_cache::{
    set_image_cache_budget_bytes, ImageCache, ImageHash, DEFAULT_IMAGE_CACHE_BUDGET_BYTES,
    MAX_IMAGE_CACHE_BUDGET_BYTES,
};

pub use image_source::{ImageDecodeError, ImageSource, ImageUrlError};

// P4.5 main maker: re-export the one-shot Url-variant warn flag's
// test-only accessors. `#[doc(hidden)]` because they are an internal
// affordance for the
// `image_url_variant_direct_decode_warns_once.rs` ship-gate; user code
// must not consume them.
#[doc(hidden)]
#[cfg(any(test, feature = "__test-support"))]
pub use image_source::__url_variant_warned_for_test;

pub use paint::{ImagePaint, LinearGradient, Paint, RadialGradient};
pub use painter::{Painter, PdfDestination};
pub use paragraph::{
    paragraph_decoration_rects, Paragraph, ParagraphDecorationLine, ParagraphDecorations,
    ParagraphPlacement, ParagraphUnderline, TextBox, TEXT_GRID_STEP,
};
pub use path::{Path, PathBuilder, PathSegment};
pub use recorded_paragraph::{ParagraphRecorder, RecordedParagraph};
pub use shadow::Shadow;
#[cfg(feature = "skia")]
pub use skia::{SkiaPainter, WindowPainterState};

// Phase 7 (p7-05 / E4 + p7-07 / E6) — the ONE logical→physical Metal swap-chain
// recompute SSOT (R2 — INDEX caveat #10) + its logical-pixel `Size` input type,
// re-exported at the crate root (the `snap_*` pattern) so the platform
// resize/handoff arms + the Metal painter name ONE copy of the math as
// `openapp_paint::metal_drawable_dims` / `openapp_paint::metal_contents_scale`.
// FEATURE-AGNOSTIC pure arithmetic (no skia / GPU / metal-rs) — builds on every
// target, including non-macOS CI. `metal_drawable_dims` + `Size` landed by E4
// (p7-05, resize-trigger drawableSize); E6 (p7-07, scale-trigger contentsScale)
// adds the sibling `metal_contents_scale` to the same module — both consume the
// ONE shared SSOT. NOT `gpu-metal`-gated.
pub use metal::{metal_contents_scale, metal_drawable_dims, Size};

// Round-to-pixel snapping helpers for crisp thin-line primitives
// (ARCH §7.2 step 4 / v0.1 polish). The `snap` module is also public so
// the unit-witness suite + widget consumers can reach the bare helpers.
pub use snap::{snap_edge, snap_fill_extent, snap_fill_rect, snap_stroke_center, snap_stroke_rect};

pub use stroke::{Stroke, StrokeCap, StrokeJoin, StrokePattern};

// Its docs spell the target of each `Paragraph` link: the short label resolves only with the
// `skia` feature, and with that feature rustdoc calls the spelled target redundant.
#[allow(rustdoc::redundant_explicit_links)]
pub mod cache;
mod color;
mod color_util;

// Phase 6.3 (p63-06) — HSV<->RGB conversion (`impl Color` block); see the
// crate-root `pub use color_convert::*;` above.
pub mod color_convert;

mod damage;

// C1 (runtime-effect fill) — the `EffectParams` value type (`effect`) + the
// compile-once shader cache (`effect_cache`), re-exported via the `pub use`s
// above. `effect_cache` mirrors `gradient_cache`.
mod effect;

#[cfg(any(feature = "skia", test))]
mod build_policy;
mod effect_cache;
mod error;
mod font;
mod glyph_paint;

mod gradient_cache;

// Phase 6.1 C1a (p61-11) — the `Icon` vector resource. `pub mod` so the
// (`#[cfg(any(test, feature = "__test-support"))]`) `rasterize_to_rgba_for_test`
// readback entry is reachable from the behavioral witness, mirroring the
// crate's other __test-support surfaces.
pub mod icon;

mod directional_image;
mod image;
mod image_cache;
mod image_source;
mod ink;

// Phase 7 (p7-05 / E4) — the feature-agnostic Metal swap-chain geometry SSOT
// (the `metal_drawable_dims` logical→physical recompute + its `Size` input).
// `pub` so the spec_red source-presence guard reads the declared SSOT; the
// crate-root re-export above is the load-bearing public surface.
pub mod metal;

// `MemoEq` / `ReflexiveEq` declarations for this crate's public value types —
// what makes `Color`, `Stroke`, `Shadow`, … usable as an
// `openapp_signals::derived` output. Impl-only module; nothing to re-export.
mod memo_eq_impls;

mod paint;
mod shading;
pub use shading::{PatternPaint, Shading, ShadingColor, ShadingDensity, ShadingPattern};
mod painter;
mod paragraph;
mod path;
mod recorded_paragraph;
mod shadow;

// GAPS G73 — the rasterized-drop-shadow cache lives ONLY under `skia` (its
// entry payload is a `skia_safe::Image`); consumed exclusively by the
// `SkiaPainter::draw_shadow` blit path.
#[cfg(feature = "skia")]
mod shadow_cache;

#[cfg(feature = "skia")]
mod skia;
pub mod snap;
mod stroke;

#[cfg(any(feature = "__test-support", all(test, feature = "skia")))]
pub mod test_support;

mod box_border;
pub use box_border::paint_box_border;

/// How many samples a cost report takes: `full` of them, divided like the
/// other long tests by `OPENAPP_STRESS_DIVISOR` (10 unless set, 1 in full
/// runs), and at least one.
#[cfg(test)]
fn test_samples(full: usize) -> usize {
    let divisor = openapp_env::var("OPENAPP_STRESS_DIVISOR")
        .ok()
        .and_then(|value| value.parse().ok())
        .filter(|&divisor| divisor > 0)
        .unwrap_or(10);
    (full / divisor).max(1)
}

mod local_paint;
pub use local_paint::{LocalPaintScope, PaintAuthority, PaintOwnerGuard, PaintOwnerKey};

/// Workspace-only plumbing — OUTSIDE semver (see the module docs).
#[doc(hidden)]
pub mod __private;

/// **Test support** — the door through which a test fake
/// implements the sealed [`Painter`]. Workspace-only, outside semver; absent
/// from the app world.
#[doc(hidden)]
#[cfg(any(test, feature = "__test-support"))]
pub use painter::sealed::Painter as PainterSealForTest;

/// Declare this crate's owned test-state resets as std-only data (workspace-only,
/// outside semver); `openapp_test_worker::reset_registry::declare` composes them.
#[doc(hidden)]
#[cfg(any(test, feature = "__test-support"))]
pub fn __test_resets() -> openapp_trace::__test_reset::Declarations {
    openapp_trace::__test_reset::declarations(|registry| {
        image_source::register_resets(registry)?;
        Ok(())
    })
}

// api-h1-census (public-API policy P6): the auto traits of the value types an
// app stores across threads are pinned here, in the defining crate, so a field
// that drops `Send` / `Sync` (an `Rc`, a `Cell`) fails this crate's build
// instead of silently breaking a downstream app.
const _: () = {
    const fn assert_send_sync<T: Send + Sync + ?Sized>() {}
    assert_send_sync::<Color>();
    assert_send_sync::<Paint>();
    assert_send_sync::<Stroke>();
    assert_send_sync::<Image>();
};
