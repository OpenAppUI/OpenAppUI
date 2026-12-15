//! Workspace-only plumbing — **OUTSIDE semver**.
//!
//! The release ships ONE package; the sub-crates are internal and pinned
//! with `=`. This module is the seam a sibling crate reaches that an app
//! never sees: the umbrella does not re-export it (pinned by
//! `tests/misc_13/conf_foreign_crates_off_the_umbrella.rs`), it is
//! `#[doc(hidden)]`, and its shape may change in any release. Everything
//! here names a backend type on purpose — that is why it is here and not on
//! the painter's public surface (hazard A6):
//!
//! - the Skia raster present path: `openapp-platform` owns the softbuffer
//!   surface and hands the frame buffer to `begin_frame_into` /
//!   `begin_frame` / `with_cache_config`.
//! - the shaped-text recording input: `openapp-text` freezes a laid-out
//!   Skia paragraph into a `ParagraphRecorder` through
//!   `record_native_text`.
//! - the font services `openapp-text` builds its collections on:
//!   `font_typeface` / `default_font_manager`.
//!
//! The umbrella-reachable `SkiaPainter` / `WindowPainterState` /
//! `ParagraphRecorder` / `Font` keep every method that names only openapp
//! types.

/// Experimental composition contracts and deterministic full-frame oracle.
#[path = "compositor/mod.rs"]
pub mod compositor;

#[cfg(feature = "skia")]
use openapp_geo::space::{Local, Point};

#[cfg(feature = "skia")]
use crate::{Font, PaintCacheConfig, ParagraphRecorder, SkiaPainter, WindowPainterState};

/// Begin a Skia raster frame over the caller's softbuffer frame buffer with
/// a fresh per-frame cache set. `buffer.len()` must equal
/// `size_px.0 * size_px.1`. See `SkiaPainter`'s frame lifecycle docs.
#[cfg(feature = "skia")]
pub fn begin_frame<'s, D, W>(
    buffer: softbuffer::Buffer<'s, D, W>,
    size_px: (u32, u32),
    scale_factor: f32,
    clear_color: crate::Color,
) -> SkiaPainter<'s>
where
    D: raw_window_handle::HasDisplayHandle + 's,
    W: raw_window_handle::HasWindowHandle + 's,
{
    SkiaPainter::begin_frame(buffer, size_px, scale_factor, clear_color)
}

/// `begin_frame` with an explicit paint-cache configuration.
#[cfg(feature = "skia")]
pub fn with_cache_config<'s, D, W>(
    buffer: softbuffer::Buffer<'s, D, W>,
    size_px: (u32, u32),
    scale_factor: f32,
    cache_config: PaintCacheConfig,
    clear_color: crate::Color,
) -> SkiaPainter<'s>
where
    D: raw_window_handle::HasDisplayHandle + 's,
    W: raw_window_handle::HasWindowHandle + 's,
{
    SkiaPainter::with_cache_config(buffer, size_px, scale_factor, cache_config, clear_color)
}

/// Begin a frame over the caller's frame buffer, resuming the per-window
/// retained state (surface, caches, counters) a previous
/// `SkiaPainter::end_frame_back_into` returned. The production present path.
#[cfg(feature = "skia")]
pub fn begin_frame_into<'s, D, W>(
    state: WindowPainterState,
    buffer: softbuffer::Buffer<'s, D, W>,
    size_px: (u32, u32),
    scale_factor: f32,
    clear_color: crate::Color,
) -> SkiaPainter<'s>
where
    D: raw_window_handle::HasDisplayHandle + 's,
    W: raw_window_handle::HasWindowHandle + 's,
{
    SkiaPainter::begin_frame_into(state, buffer, size_px, scale_factor, clear_color)
}

/// Freeze known shaped text into the recorder's owned glyph drawing data on
/// an isolated recording canvas. No paragraph reference or native callback
/// is retained, and the input cannot access or read a receiving frame.
#[cfg(feature = "skia")]
pub fn record_native_text(
    recorder: &mut ParagraphRecorder,
    paragraph: &skia_safe::textlayout::Paragraph,
    origin: Point<Local>,
) {
    recorder.native_text(paragraph, origin)
}

/// [`record_native_text`] for the assigned visual `lines` only, preserving
/// their original coordinates, glyphs, decorations and fonts (the RDA feature
/// heat's per-line freeze; was `ParagraphRecorder::native_text_lines` over the
/// sealed `NativeParagraphInput`). Never performs paragraph layout.
#[cfg(feature = "skia")]
pub fn record_native_text_lines(
    recorder: &mut ParagraphRecorder,
    paragraph: &skia_safe::textlayout::Paragraph,
    origin: Point<Local>,
    lines: std::ops::Range<usize>,
) {
    recorder.native_text_lines(paragraph, origin, lines)
}

/// The validated Skia typeface behind a `Font`; backend consumers share it.
#[cfg(feature = "skia")]
pub fn font_typeface(font: &Font) -> &skia_safe::Typeface {
    crate::font::font_typeface(font)
}

/// One immutable platform font manager per render thread; clones retain it.
#[cfg(feature = "skia")]
pub fn default_font_manager() -> skia_safe::FontMgr {
    crate::font::default_font_manager()
}

/// Text shaping shares the existing painter stroke conversion. Fill returns
/// None so ordinary text keeps its exact historical native style path.
#[cfg(feature = "skia")]
pub fn glyph_paint(recipe: crate::GlyphPaint, color: crate::Color) -> Option<skia_safe::Paint> {
    recipe.native(color)
}

/// The seal of [`crate::Paragraph`] (policy P2, api Q): `Paragraph` is
/// consume-only, so an app never implements it. This crate's own paragraphs
/// and `openapp-text`'s laid-out paragraphs implement this seal; a test fake
/// implements it beside its `Paragraph` impl. The umbrella never reaches this
/// module, so the seal is no app door (the public-API census
/// admits a `#[doc(hidden)] pub mod __private` / `__sealed` supertrait while
/// it stays umbrella-unreachable).
pub trait ParagraphSeal {}

/// Apply a resolved composition style before its foreground. A group material
/// samples the parent before opening the group's transparent scope. The caller
/// closes an optional group with `pop_layer` after all foreground descendants.
#[cfg(feature = "__runtime-internal")]
pub fn begin_composition(
    painter: &mut dyn crate::Painter,
    bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    radius: f32,
    material: crate::BackdropMaterial,
    group_opacity: Option<f32>,
    opaque: bool,
) {
    if material.is_enabled()
        && !opaque
        && crate::painter::sealed::Painter::record_material(
            painter,
            CompositionPermit { _private: () },
            bounds,
            radius,
            material,
            group_opacity,
        )
    {
        return;
    }
    if let Some(opacity) = group_opacity {
        painter.push_layer(opacity);
    }
    if material.is_enabled() {
        painter.fill_rrect(
            bounds,
            radius,
            &crate::Paint::Solid(material.opaque_fallback()),
        );
    }
}

/// Legacy retained targets keep overlays off their backing store. Scene graph
/// recorders use ordinary draw order and inherit the no-op capability.
#[cfg(feature = "__runtime-internal")]
pub fn prepare_overlay_target(painter: &mut dyn crate::Painter) -> bool {
    crate::painter::sealed::Painter::prepare_overlay_target(
        painter,
        CompositionPermit { _private: () },
    )
}
/// The ink log's data types.
#[cfg(feature = "__runtime-internal")]
pub use crate::ink::{DeviceRect, InkEvent, InkPhase};

/// Start this frame's ink log. False when the target keeps none.
#[cfg(feature = "__runtime-internal")]
pub fn ink_begin(painter: &mut dyn crate::Painter) -> bool {
    crate::painter::sealed::Painter::ink_begin(painter, CompositionPermit { _private: () })
}
/// Name the widget entry about to paint (zero: none) and the ink bounds it
/// declares in the current coordinates.
#[cfg(feature = "__runtime-internal")]
pub fn ink_owner(
    painter: &mut dyn crate::Painter,
    owner: u64,
    phase: InkPhase,
    bounds: Option<openapp_geo::space::Rect<openapp_geo::space::Committed>>,
) {
    crate::painter::sealed::Painter::ink_owner(
        painter,
        CompositionPermit { _private: () },
        owner,
        phase,
        bounds,
    );
}
/// Open (`Some(viewport)`) or close (`None`) a scroll viewport's content.
#[cfg(feature = "__runtime-internal")]
pub fn ink_scope(painter: &mut dyn crate::Painter, key: Option<u64>) {
    crate::painter::sealed::Painter::ink_scope(painter, CompositionPermit { _private: () }, key);
}
/// Bracket content that stays put inside its scroll viewport.
#[cfg(feature = "__runtime-internal")]
pub fn ink_pinned(painter: &mut dyn crate::Painter, on: bool) {
    crate::painter::sealed::Painter::ink_pinned(painter, CompositionPermit { _private: () }, on);
}
/// Take the ink log gathered since [`ink_begin`].
#[cfg(feature = "__runtime-internal")]
pub fn ink_take(painter: &mut dyn crate::Painter) -> Option<Vec<InkEvent>> {
    crate::painter::sealed::Painter::ink_take(painter, CompositionPermit { _private: () })
}
/// Move the retained pixels of `rect` by whole device pixels. False when the
/// target moved nothing, in which case the caller repaints.
#[cfg(feature = "__runtime-internal")]
pub fn shift_pixels(painter: &mut dyn crate::Painter, rect: DeviceRect, dx: i32, dy: i32) -> bool {
    crate::painter::sealed::Painter::shift_pixels(
        painter,
        CompositionPermit { _private: () },
        rect,
        dx,
        dy,
    )
}
/// Internal legacy-target diagnostic, not an app composition operation.
#[cfg(feature = "__runtime-internal")]
pub fn is_overlay_target(painter: &dyn crate::Painter) -> bool {
    crate::painter::sealed::Painter::is_overlay_target(painter, CompositionPermit { _private: () })
}

/// Unconstructible outside this module; keeps renderer capabilities from
/// becoming callable app operations through Painter's sealed supertrait.
#[cfg(feature = "__runtime-internal")]
pub struct CompositionPermit {
    _private: (),
}

/// Native shaped-run backgrounds use the generic paint source producer. This
/// workspace-only bridge keeps backend types off the umbrella public surface.
#[cfg(feature = "skia")]
pub fn shading_background(
    shading: crate::Shading,
    foreground: crate::Color,
    background: crate::Color,
) -> skia_safe::Paint {
    let paint = shading.paint(
        openapp_geo::space::Point::<openapp_geo::space::Committed>::new(0., 0.),
        foreground,
        background,
    );
    crate::skia::paint_convert::build_native_background(&paint)
}
