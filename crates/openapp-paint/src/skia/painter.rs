//! `SkiaPainter` — the reference [`crate::Painter`] backend (CPU raster).
//!
//! Wraps a Skia raster `Surface` (cached via [`super::RasterSurface`]) and
//! borrows a `softbuffer::Buffer<'_>` for the duration of one frame. On
//! [`SkiaPainter::end_frame`] the painter flushes Skia, peeks the surface
//! pixmap, swizzles BGRA8 → 0x00RRGGBB into the softbuffer slice (see the
//! [`super::blit`] module), and presents.
//!
//! This is the default painter. Other backends implement the trait
//! against their own surfaces; the Metal GPU path behind `gpu-metal` is a
//! separate backend, not this module.
//!
//! ## Object safety
//!
//! [`crate::Painter`] is object-safe; [`SkiaPainter`] is `Sized`. The
//! platform layer hands a `&mut dyn Painter` to user code via
//! `App::draw`; openapp-platform constructs a `SkiaPainter` and reborrows
//! through the trait object.
//!
//! ## Type erasure of softbuffer's `D` / `W` generics
//!
//! `softbuffer::Buffer<'_, D, W>` carries the display/window handle types
//! from the platform backend. [`SkiaPainter`] must NOT propagate those
//! generics because the platform layer gives every `App::draw` body the
//! same `&mut dyn Painter`. We type-erase by storing a `FnOnce` that
//! captures the buffer and performs both the swizzle write AND
//! `buffer.present()` at `end_frame`.

use std::sync::Arc;

use openapp_geo::Affine;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use skia_safe::Rect as SkRect;
use softbuffer::Buffer;

// softbuffer 0.4 re-exports `HasDisplayHandle` / `HasWindowHandle` as
// private traits internally (the public re-exports went away between
// 0.3 and 0.4); the canonical path now is `raw_window_handle::*`.
use raw_window_handle::{HasDisplayHandle, HasWindowHandle};

use crate::{
    cache::PaintCache,
    skia::{blit, paint_convert, surface::RasterSurface},
    EffectCache, EffectParams, GradientCache, Image, ImageCache, ImageDecodeError, ImageHash,
    Paint, PaintCacheConfig, Painter, Paragraph, Path, Shadow, ShadowCache, ShadowKey,
    ShadowRaster, Stroke,
};

/// Closure that writes the pre-swizzled `0x00RRGGBB` slice into the
/// softbuffer buffer and then calls `buffer.present()`. Takes the swizzled
/// source slice so the caller does the BGRA→0x00RRGGBB transform; the
/// closure body just `copy_from_slice`s and presents.
///
/// The closure is `FnOnce` because softbuffer's `Buffer::present` consumes
/// `self`. Boxed so it lives behind a trait object — that's what erases
/// softbuffer's `D, W` generic params from [`SkiaPainter`]'s public type.
type PresentFn<'s> = Box<dyn FnOnce(&[u32]) + 's>;

/// One-shot latches for the softbuffer present path's warnings: a skipped
/// or failed present is reported once per process, not per
/// frame, and never swallowed silently.
static SOFTBUFFER_LEN_MISMATCH: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);
static SOFTBUFFER_PRESENT_FAILED: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

/// `log::warn!` the message from `msg` the first time `latch` is hit; returns
/// whether it warned.
fn warn_softbuffer_once(
    latch: &std::sync::atomic::AtomicBool,
    msg: impl FnOnce() -> String,
) -> bool {
    if latch.swap(true, std::sync::atomic::Ordering::Relaxed) {
        return false;
    }
    log::warn!("{}", msg());
    true
}

/// **Frame-dump support.** Process-global monotonic frame
/// counter for `OPENAPP_DUMP_FRAME_NUMBERED=1`. Increments once per
/// `end_frame` call when the env var is set. Atomic so concurrent
/// painters in tests don't race; production has one painter per
/// window so contention is negligible.
///
/// The counter starts at 0; the first frame written gets suffix
/// `.frame.1.png` (the post-increment value). This matches the human
/// expectation of "frame 1 = first frame painted." The counter is
/// process-global, NOT per-painter — multi-window apps will
/// interleave frames in the suffix space; this is documented at the
/// dump-write call site.
static NUMBERED_DUMP_COUNTER: std::sync::atomic::AtomicUsize =
    std::sync::atomic::AtomicUsize::new(0);

/// **The shared env-gated frame-dump.** Snapshot
/// `surface` as a PNG and write it when `OPENAPP_DUMP_FRAME=/path.png` is set
/// (with `.frame.{N}.png` numbering when `OPENAPP_DUMP_FRAME_NUMBERED=1`). The
/// ONE dump path both [`SkiaPainter::end_frame`] (raster) AND
/// the test-only legacy Metal painter (GPU) route through —
/// so the unattended-screenshot harness works on the default-on Metal backend
/// too (every window elects Metal by default, so a dump that lived only
/// in the softbuffer path would leave the harness dark on the shipping config).
///
/// A raster surface needs no context to read back; a Graphite frame is read
/// back by the compositor and written through [`write_frame_dump`]. Both read the SAME env vars,
/// increment the SAME process-global numbered counter, and write the SAME
/// filename shape — so a numbered run interleaving raster + GPU windows shares
/// one suffix space (matching the documented multi-window behavior).
pub(crate) fn dump_frame_if_env(surface: &mut skia_safe::Surface) {
    if openapp_env::frame_dump_policy().is_none() {
        return;
    }
    if let Some(snap) =
        surface
            .image_snapshot()
            .encode(None, skia_safe::EncodedImageFormat::PNG, None)
    {
        write_frame_dump(snap.as_bytes());
    }
}

/// Writes an encoded PNG frame to the [`dump_frame_if_env`] destination, for a
/// GPU path that reads its frame back itself (Graphite). No-op when the
/// `OPENAPP_DUMP_FRAME` policy is unset.
pub(crate) fn write_frame_dump(png: &[u8]) {
    let Some((path, numbered)) = openapp_env::frame_dump_policy() else {
        return;
    };
    let final_path = if numbered {
        let n = NUMBERED_DUMP_COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
        std::path::PathBuf::from(format!("{}.frame.{n}.png", path.display()))
    } else {
        path
    };
    let _ = std::fs::write(&final_path, png);
}

// ldev-05 / lplat-22: capture the alpha-free slice handed to softbuffer. This
// diagnostic is opt-in, like OPENAPP_DUMP_FRAME, and never substitutes the
// alpha-retaining Skia snapshot for a presented-buffer observation.
fn dump_present_if_env(size: (u32, u32), pixels: &[u32]) {
    let Some(path) = openapp_env::present_dump_path() else {
        return;
    };
    if u64::from(size.0) * u64::from(size.1) != pixels.len() as u64 {
        return; // A resize race has no trustworthy two-dimensional capture.
    }
    let mut bytes = Vec::with_capacity(8 + pixels.len() * 4);
    bytes.extend_from_slice(&size.0.to_le_bytes());
    bytes.extend_from_slice(&size.1.to_le_bytes());
    for pixel in pixels {
        bytes.extend_from_slice(&pixel.to_le_bytes());
    }
    let temporary = path.with_extension(format!("openapp-{}.tmp", std::process::id()));
    if let Err(error) =
        std::fs::write(&temporary, bytes).and_then(|()| std::fs::rename(&temporary, &path))
    {
        let _ = std::fs::remove_file(&temporary);
        log::warn!("softbuffer: presented-buffer capture failed: {error}");
    }
}

/// **Paint-cache persistence.** Persistent per-window painter state.
///
/// Bundles the cross-frame-persistent parts of [`SkiaPainter`]: the
/// paint-cache LRU, the cached Skia raster surface, the swizzle
/// scratch buffer, and the cumulative outcome-trace counters. The
/// production redraw path holds one
/// `WindowPainterState` per window (canonically
/// `OwnedWindow.painter` in `openapp-platform`); each frame
/// constructs a transient [`SkiaPainter`] borrowing this state via
/// `SkiaPainter::begin_frame_into`.
///
/// **Why a separate type?** If the whole `SkiaPainter` were
/// constructed per frame, the paint-cache inside it would be
/// destroyed every frame and never hit. Persisting `SkiaPainter`
/// directly across frames would require parameterising the holder
/// over the per-frame softbuffer-`Buffer` borrow lifetime — that
/// lifetime is not expressible on a field of an owned struct in a
/// `HashMap`. `WindowPainterState` solves this by storing the
/// lifetime-free persistent state separately; the per-frame
/// `SkiaPainter<'s>` borrows from it. The per-window persistent state
/// (LRU + raster + swizzle) survives; the lifetime-bearing painter
/// remains short-lived.
///
/// `!Send + !Sync` by construction (the paint-cache field's
/// `Arc<dyn Paragraph>` value type doesn't bound `Send + Sync`),
/// matching the single-threaded render model.
pub struct WindowPainterState {
    /// Cached Skia raster surface. The [`RasterSurface::ensure`]
    /// call inside [`SkiaPainter::begin_frame_into`] is no-op on
    /// same-size frames; resizes the surface on physical-size change.
    raster: RasterSurface,
    /// Per-window paint-cache LRU. Survives across frames so the
    /// `draw_paragraph_cached` lookup amortizes laid-out-paragraph
    /// cost. Default capacity 256 entries per
    /// [`PaintCacheConfig::default`].
    cache: PaintCache,
    /// Swizzle scratch carried across the per-frame painter handoff.
    ///
    /// This scratch is not a high-water-mark buffer (a
    /// persistent buffer whose capacity is retained across size-down
    /// frames so the on-screen blit is allocation-free). softbuffer
    /// is the best-effort fallback, not the hot path, so `end_frame`
    /// sizes this scratch LENGTH-EXACT to the surface's `width*height` each
    /// frame. The field is retained only to carry the (possibly-grown)
    /// allocation across the painter handoff and to back the test-only
    /// capacity accessors.
    swizzle_buf: Vec<u32>,
    /// Cumulative cache hits across this state's lifetime. Surfaced
    /// via [`Self::cache_hits`] for the paint-cache tests + the
    /// perf gate that asserts hit-ratio > 0.8 on
    /// steady-state frames.
    glyph_count_lifetime: u64,
    /// Cumulative pixel count painted across this state's lifetime.
    /// Pairs with [`Self::glyph_count_lifetime`] for steady-state
    /// outcome attribution.
    fill_pixel_count_lifetime: u64,
    /// Per-window LRU of decoded images. Survives
    /// across frames so the [`crate::Painter::draw_image_cached`]
    /// lookup amortizes Skia decode cost across paints. Default
    /// budget [`crate::DEFAULT_IMAGE_CACHE_BUDGET_BYTES`] (256 MiB by default).
    ///
    /// Per-window scope;
    /// thread-local (the field's `skia_safe::Image`
    /// payload is `!Send`).
    image_cache: ImageCache,
    /// Per-window cache of compiled gradient
    /// shaders. Same per-window scope as `image_cache`; smaller
    /// suggested capacity ([`crate::GradientCache::DEFAULT_CAPACITY`]
    /// = 64) because the gradient working set is small in
    /// steady-state UI.
    gradient_cache: GradientCache,
    /// **C1 (runtime-effect fill)** — per-window cache of compiled SkSL
    /// runtime-effect shaders, consumed by the `fill_rect_effect` op. Same
    /// per-window scope as `gradient_cache`; moved in/out of the per-frame
    /// [`SkiaPainter`] alongside it so an SkSL source compiles once and is
    /// reused across every rect AND every frame.
    effect_cache: EffectCache,
    /// **GAPS G73** — per-window cache of rasterized drop-shadow layers,
    /// consumed by the `draw_shadow` blit path. Same per-window scope as
    /// `image_cache`; moved in/out of the per-frame [`SkiaPainter`]
    /// alongside it so a STATIC chrome shadow blurs ONCE and every
    /// subsequent frame blits the cached raster instead of re-running the
    /// Gaussian blur (the 4.15 ms full-repaint cost G73 removes).
    shadow_cache: ShadowCache,
    rounded_coverage: super::rounded_coverage::RoundedCoverage,
    /// **Full-clear observability (headless harness surface
    /// lifecycle).** Records whether the MOST RECENT
    /// [`SkiaPainter::begin_test_frame_into`] consumed this state's
    /// `needs_full_clear` arm (i.e. that frame took the fresh/realloc
    /// whole-surface backdrop path). `false` on a steady-state
    /// same-size tick where the persistent surface retained its prior
    /// pixels. Surfaced via [`Self::took_full_clear_last_frame_for_test`]
    /// so the harness engagement witness can assert partial-repaint
    /// ENGAGEMENT (a steady tick is NOT a full clear) — the exact
    /// discriminator that was blind while `RasterSurface::with_existing`
    /// armed `needs_full_clear` on every per-tick `for_test` rebuild.
    /// Only written on the [`SkiaPainter::begin_test_frame_into`] /
    /// [`SkiaPainter::end_test_frame_into`] persistent path; the
    /// production `begin_frame_into` path leaves it untouched (that path
    /// reads the arm directly, never round-trips through this field).
    #[allow(dead_code)] // test-frame diagnostic mirror; see the doc above
    took_full_clear_last_frame: bool,
    /// **The composite destination** a frame with an overlay open
    /// presents: the store blitted over, then the overlay passes. Allocated on
    /// an engaged frame (an app that never opens an overlay never allocates
    /// it), per window, sized to the store on every engage, and given back
    /// by the first painted frame that does not engage: a window whose
    /// overlay has closed holds one window of pixels, not two.
    composite: RasterSurface,
    /// The last frame presented [`Self::composite`] (it engaged
    /// the overlay phase), so readback takes the composite, not the store.
    #[cfg(any(test, feature = "__test-support"))]
    last_frame_composited: bool,
}

/// The composite a finished frame hands back to its window: the surface when
/// the frame presented it, an unallocated one otherwise. Every engaged frame
/// overwrites the whole composite from the store before drawing, so nothing
/// in a kept one is ever read again once a frame has gone without it.
fn kept_composite(composite: Option<RasterSurface>, engaged: bool) -> RasterSurface {
    match composite {
        Some(composite) if engaged => composite,
        _ => RasterSurface::new(),
    }
}

impl WindowPainterState {
    /// Whether the composite destination holds pixels right now.
    #[cfg(test)]
    pub(crate) fn composite_allocated_for_test(&mut self) -> bool {
        self.composite.as_mut().is_some()
    }

    /// Construct a fresh per-window painter state with the default
    /// [`PaintCacheConfig`] (capacity 256).
    pub fn new() -> Self {
        Self::with_cache_config(PaintCacheConfig::default())
    }

    /// Construct with an explicit [`PaintCacheConfig`].
    pub fn with_cache_config(config: PaintCacheConfig) -> Self {
        Self {
            raster: RasterSurface::new(),
            cache: PaintCache::new(config),
            swizzle_buf: Vec::new(),
            glyph_count_lifetime: 0,
            fill_pixel_count_lifetime: 0,
            image_cache: ImageCache::default(),
            gradient_cache: GradientCache::new(GradientCache::DEFAULT_CAPACITY),
            effect_cache: EffectCache::new(EffectCache::DEFAULT_CAPACITY),
            shadow_cache: ShadowCache::new(ShadowCache::DEFAULT_BUDGET_BYTES),
            rounded_coverage: super::rounded_coverage::RoundedCoverage::new(),
            took_full_clear_last_frame: false,
            composite: RasterSurface::new(),
            #[cfg(any(test, feature = "__test-support"))]
            last_frame_composited: false,
        }
    }

    /// **Headless harness surface lifecycle.** Construct a
    /// persistent per-window state whose backing `RasterSurface` is
    /// EAGERLY allocated to `size_px` — mirroring how the production
    /// [`Self::new`] + first `SkiaPainter::begin_frame_into` leave a
    /// window's state after frame 1: a live surface with its one-shot
    /// `needs_full_clear` arm SET (a `surfaces::raster` allocation is
    /// zero-init transparent-black, so the first frame legitimately full
    /// -clears). Subsequent [`SkiaPainter::begin_test_frame_into`] calls
    /// at the SAME size do NOT re-arm — exactly the production arm-once
    /// lifecycle (`RasterSurface::ensure` arms on realloc only). The
    /// [`HeadlessHarness`](../../../openapp_platform/headless/index.html)
    /// owns one of these across ticks instead of rebuilding a
    /// `for_test` painter (which armed `needs_full_clear` per tick via
    /// `RasterSurface::with_existing`, making EVERY headless frame a
    /// full clear, which hid partial-repaint behavior from the harness).
    ///
    /// Foreign-type discipline: `size_px` is a plain `(u32, u32)`; no
    /// `skia_safe` type leaks the signature, so this is `pub` under the
    /// __test-support gate without triggering the Q18 exemption caveat.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn for_test_raster(size_px: (u32, u32)) -> Self {
        let mut state = Self::new();
        // Eagerly allocate so the first tick's `ensure` is a no-op
        // same-size call (its arm was set HERE) — the surface then
        // persists across ticks and re-arms only on a real resize.
        state.raster.ensure(size_px.0, size_px.1);
        state
    }

    /// Test-support readback borrow of the persistent
    /// backing surface, so the harness can `read_pixels` after a frame
    /// without draining (and thus dropping) the `RasterSurface`
    /// lifecycle state. `None` before the first successful `ensure`
    /// (zero-size window).
    ///
    /// The surface the last frame PRESENTED — the composite when
    /// that frame engaged the overlay phase, the store otherwise.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn surface_mut_for_test(&mut self) -> Option<&mut skia_safe::Surface> {
        if self.last_frame_composited {
            self.composite.as_mut()
        } else {
            self.raster.as_mut()
        }
    }

    /// **Test door onto the persistence STORE**: the retained
    /// surface the widget tree paints into, whatever the frame presented.
    /// Store purity is witnessed through it: after a frame with an overlay
    /// open, the store holds no overlay pixel. `None` before the first
    /// successful `ensure`.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn store_surface_mut_for_test(&mut self) -> Option<&mut skia_safe::Surface> {
        self.raster.as_mut()
    }

    /// Test support: ensure the persistent surface matches
    /// `(width, height)` physical px, re-allocating (and re-arming the
    /// one-shot `needs_full_clear`) on a size mismatch. A no-op
    /// same-size call in steady state. The harness calls this on the
    /// readback path so a `resize()` that deferred its realloc to the
    /// next `tick` still yields a correctly-sized surface if the caller
    /// reads pixels before that tick — the Rank-11 no-stale-geometry
    /// contract, preserved under the persistent-state design.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn ensure_size_for_test(&mut self, width: u32, height: u32) {
        self.raster.ensure(width, height);
    }

    /// Did the most recent [`SkiaPainter::begin_test_frame_into`]
    /// take the fresh/realloc whole-surface full-clear path? `true` on
    /// the first frame after (re)allocation; `false` on a steady-state
    /// same-size tick where the persistent surface retained its prior
    /// pixels. The engagement discriminator: a partial-repaint steady
    /// tick must NOT be a full clear.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn took_full_clear_last_frame_for_test(&self) -> bool {
        self.took_full_clear_last_frame
    }

    /// **Fault injection** — arm the persistent surface's one-shot
    /// `needs_full_clear` so the NEXT [`SkiaPainter::begin_test_frame_into`]
    /// takes the whole-surface full-clear path (and reports
    /// [`Self::took_full_clear_last_frame_for_test`] `true`), exactly as a
    /// fresh/resized surface's first frame does — without a real
    /// (re)allocation. The `HeadlessHarness::faults().force_full_clear_next()`
    /// knob reaches this to model a driver/compositor forcing a full clear
    /// mid-life; the arm self-consumes after that one frame
    /// (`take_needs_full_clear`), so a subsequent steady tick is a partial
    /// repaint again. No-op on a state whose surface is not yet allocated
    /// (a zero-size window) — there is nothing to clear.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn arm_full_clear_for_test(&mut self) {
        self.raster.arm_needs_full_clear();
    }

    /// Expose the per-window [`crate::ImageCache`] for the
    /// resource-budget checks + the
    /// `tests/image_cache_lru_eviction.rs` ship-gate. Production
    /// callers route through [`crate::Painter::draw_image_cached`];
    /// this readback surface is for observability only.
    pub fn image_cache(&self) -> &ImageCache {
        &self.image_cache
    }

    /// Expose the per-window [`crate::GradientCache`] for the
    /// resource-budget checks + the
    /// `tests/gradient_cache_epsilon_match.rs` ship-gate.
    pub fn gradient_cache(&self) -> &GradientCache {
        &self.gradient_cache
    }

    /// Expose the per-window [`crate::EffectCache`] for the
    /// resource-budget checks + the runtime-effect ship-gate (assert
    /// compile-once across frames via [`crate::EffectCache::hit_count`] /
    /// [`crate::EffectCache::miss_count`]). Production callers route through
    /// [`crate::Painter::fill_rect_effect`]; this readback is observability only.
    pub fn effect_cache(&self) -> &EffectCache {
        &self.effect_cache
    }

    /// Expose the per-window [`crate::ShadowCache`] for the
    /// resource-budget checks + the shadow-cache ship-gates (assert
    /// blur-once-across-frames via
    /// [`crate::ShadowCache::blur_build_count`]). Production callers route
    /// through [`crate::Painter::draw_shadow`]; this readback is
    /// observability only.
    pub fn shadow_cache(&self) -> &ShadowCache {
        &self.shadow_cache
    }

    /// Cumulative cache hits. Surfaced for the paint-cache ship-gate tests
    /// + the perf-baseline ship-gate.
    pub fn cache_hits(&self) -> u64 {
        self.cache.hits
    }

    /// Cumulative cache misses. Surfaced for the paint-cache ship-gate
    /// tests + the perf-baseline ship-gate.
    pub fn cache_misses(&self) -> u64 {
        self.cache.misses
    }

    /// Current swizzle-buffer capacity. The
    /// perf-baseline ship-gate samples this at frames N+1..N+100 to
    /// assert no reallocation under same-size frames.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn swizzle_buf_capacity_for_test(&self) -> usize {
        self.swizzle_buf.capacity()
    }

    /// Test support: reset cumulative counters back to 0.
    /// Used by the perf-baseline ship-gate to compute steady-state
    /// hit ratios excluding warmup frames.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn reset_counters_for_test(&mut self) {
        self.cache.hits = 0;
        self.cache.misses = 0;
        self.glyph_count_lifetime = 0;
        self.fill_pixel_count_lifetime = 0;
    }

    /// Cumulative glyph count across the lifetime of
    /// this state. Sum of per-frame `glyph_count` deltas.
    pub fn glyph_count_lifetime(&self) -> u64 {
        self.glyph_count_lifetime
    }

    /// Cumulative pixel count across the lifetime of
    /// this state.
    pub fn fill_pixel_count_lifetime(&self) -> u64 {
        self.fill_pixel_count_lifetime
    }
}

impl Default for WindowPainterState {
    fn default() -> Self {
        Self::new()
    }
}

/// Skia raster painter that targets a [`softbuffer::Buffer<'_>`].
///
/// Lifecycle:
///
/// ```ignore
/// let mut painter = SkiaPainter::begin_frame(&mut buffer, (w, h), scale_factor);
/// // ... call Painter trait methods ...
/// painter.end_frame();          // flush + swizzle + present
/// ```
///
/// The production redraw path builds a transient painter each frame
/// from the window's persistent state via
/// `Self::begin_frame_into`. The cross-frame retention preserves:
/// - the per-window `PaintCache` LRU (otherwise re-allocated every
///   frame)
/// - the cached Skia raster surface (already same-size-cached
///   internally)
/// - the `swizzle_buf` scratch allocation (carried across the
///   painter handoff).
///
/// The per-frame `begin_frame` constructor is preserved for tests +
/// per-frame back-compat callers that don't need the LRU.
///
/// `SkiaPainter` does not own the softbuffer surface; it borrows the
/// buffer for the duration of one frame. The buffer itself lives in
/// `openapp-platform`'s window machinery.
///
/// ## Hi-DPI
///
/// `begin_frame` applies `scale(scale_factor, scale_factor)` once on the
/// underlying canvas so widget code paints in **logical** pixels. The
/// physical pixel size passed to `begin_frame` is what Skia allocates,
/// what softbuffer presents, and what the BGRA→0x00RRGGBB swizzle reads.
pub struct SkiaPainter<'s> {
    vector: Option<super::vector_page::VectorPage<'s>>,
    /// Cached raster surface. Re-used across `Painter` trait method calls
    /// for the same frame; size-keyed for cross-frame reuse (the painter
    /// is rebuilt per frame, so the cache helps only when the same size
    /// persists across frames and the surface is carried over, as
    /// [`WindowPainterState`] does).
    raster: RasterSurface,
    /// Closure that performs the final write-and-present at `end_frame`.
    /// `None` when the painter was constructed via [`Self::for_test`]
    /// (which paints into a caller-supplied surface and lets the caller
    /// read pixels back directly) or when the source surface is zero-
    /// sized (we never allocated and have nothing to present).
    present: Option<PresentFn<'s>>,
    /// Save count snapshot at frame start. `end_frame` debug-asserts that
    /// the canvas's save count matches this value, catching widget-level
    /// unbalanced save/restore.
    entry_save_count: usize,
    /// Number of `u32`s the softbuffer slice holds (== width_px × height_px).
    /// `end_frame` allocates a same-sized swizzle buffer.
    sb_pixel_count: usize,
    /// `true` when the painter was built via `for_test`.
    is_test_mode: bool,
    /// **The COMPOSITE destination** (the same split the
    /// Metal painter already has). `Some` when the painter was built from a
    /// [`WindowPainterState`] (a window's frame, production or headless);
    /// `None` for a bare surface painter, which never engages. Allocated on
    /// the first ENGAGED frame and sized to the store on every engage.
    composite: Option<RasterSurface>,
    /// This frame engaged the overlay phase: the store was
    /// blitted onto [`Self::composite`] and every op since draws there, so
    /// the overlay passes paint over a fresh copy of the tree and never into
    /// the store. Presented / read back instead of the store.
    overlay_phase: bool,
    /// The frame's scale factor, re-applied to the composite
    /// canvas at engage (the overlay passes paint in logical pixels).
    frame_scale: f32,
    /// Per-Painter paint-cache (lifetime /
    /// scope: per-Painter, per-window).
    ///
    /// One cache per [`SkiaPainter`] instance. A painter built by
    /// [`Self::begin_frame`] (or [`Self::with_cache_config`]) owns a
    /// fresh cache that lives for one frame. A painter built by
    /// [`Self::begin_frame_into`] takes the window's persistent
    /// cache out of [`WindowPainterState`] and hands it back at frame end,
    /// so production redraws keep the LRU across frames. The paint-cache
    /// ship-gate test retains a single painter
    /// across 100 frames to validate steady-state hit ratio.
    ///
    /// Holding `Arc<dyn Paragraph>` values internally; `dyn Paragraph`
    /// is not bound `Send + Sync`, so this field renders the whole
    /// struct `!Send + !Sync` by construction (Rust derives). Aligns
    /// with the single-threaded render model.
    cache: PaintCache,
    /// **Outcome-trace counter.** Total glyph count emitted by
    /// `draw_paragraph` calls since this painter was constructed. The
    /// `widget::paint` outcome-trace event reads delta values across a
    /// widget's `paint` call to attribute glyph emission per-widget.
    ///
    /// Cost contract: 1 add per `draw_paragraph` invocation, no
    /// allocation; <1% frame-time impact.
    glyph_count: u32,
    /// **Outcome-trace counter.** Cumulative pixel count painted
    /// since construction (sum of `rect.area().ceil() as u64` per
    /// `fill_rect` / `fill_rrect` / `fill_path` / `fill_circle` /
    /// `draw_paragraph`). Used by the `widget::paint` outcome-trace
    /// event to detect "invisible widget" regressions.
    fill_pixel_count: u64,
    /// Per-frame swizzle scratch for the softbuffer fallback present.
    ///
    /// This is not a high-water-mark buffer.
    /// softbuffer is the best-effort fallback, not the hot path, so
    /// [`Self::end_frame`] sizes this buffer LENGTH-EXACT to the surface's
    /// `width*height` each frame (no retained-across-size-down capacity). The
    /// field is moved in/out of [`WindowPainterState`] via
    /// [`Self::begin_frame_into`] so the allocation survives the handoff.
    swizzle_buf: Vec<u32>,
    /// Per-window LRU of decoded images consumed by
    /// [`Painter::draw_image_cached`]. Moved in/out of
    /// [`WindowPainterState`] alongside `cache` so the cache survives
    /// across frames.
    image_cache: ImageCache,
    /// Per-window cache of compiled gradient shaders
    /// consumed by `draw_paint` / `fill_rect`'s LinearGradient /
    /// RadialGradient arms. Moved in/out of [`WindowPainterState`]
    /// alongside `image_cache`.
    gradient_cache: GradientCache,
    /// **C1 (runtime-effect fill)** — per-window cache of compiled SkSL
    /// runtime-effect shaders consumed by the `fill_rect_effect` op. Moved
    /// in/out of [`WindowPainterState`] alongside `gradient_cache`.
    effect_cache: EffectCache,
    /// **GAPS G73** — per-window cache of rasterized drop-shadow layers
    /// consumed by [`Painter::draw_shadow`]. Moved in/out of
    /// [`WindowPainterState`] alongside `image_cache` so a static chrome
    /// shadow's blur amortizes across frames.
    shadow_cache: ShadowCache,
    rounded_coverage: super::rounded_coverage::RoundedCoverage,
    layers: Vec<NativeLayer>,
    /// **Bug-A (paint-damage erasure)** — the EXACT `SkPath` the most recent
    /// [`Painter::clip_to_damage_rects`] installed this frame, captured so
    /// [`Painter::clear_active_clip`]'s fresh-surface backdrop branch can
    /// re-apply it after escaping the clip (instead of dropping it and letting
    /// the widget walk paint unclipped). `None` until a damage clip is
    /// installed; consumed (reset to `None`) by `clear_active_clip`.
    damage_clip_path: Option<skia_safe::Path>,
    /// The device rectangles of the installed damage clip, and the canvas
    /// save count it was installed at; empty when no damage clip is
    /// installed. While it is installed the canvas clip lies inside their
    /// union, which lets a fill be split into one whole-pixel rectangle per
    /// damage rectangle (see `gradient_fill::areas`).
    damage_pieces: (Vec<skia_safe::IRect>, usize),
    /// This frame's ink log, once the runtime asked for one.
    ink: Option<super::ink_watch::InkWatch>,
    /// Whether fills may be held back at all. Tests that compare against
    /// immediate drawing turn it off.
    pub(super) hold_fills: bool,
    /// **Headless harness surface lifecycle** — set by
    /// [`Self::begin_test_frame_into`] when THIS frame consumed the
    /// persistent state's `needs_full_clear` arm (fresh/realloc
    /// whole-surface clear). Copied back into
    /// [`WindowPainterState::took_full_clear_last_frame`] by
    /// [`Self::end_test_frame_into`] so the persistent-tick harness can
    /// observe partial-repaint ENGAGEMENT. Always `false` on the
    /// production `begin_frame_into` / plain `for_test` paths (those do
    /// not round-trip a `WindowPainterState`).
    #[allow(dead_code)] // test-frame diagnostic mirror; see the doc above
    took_full_clear_this_frame: bool,
}

impl<'s> SkiaPainter<'s> {
    #[cfg(feature = "pdf")]
    pub(crate) fn for_pdf(canvas: &'s skia_safe::Canvas, size: openapp_geo::Size) -> Self {
        let state = WindowPainterState::new();
        Self {
            vector: Some(super::vector_page::VectorPage::new(canvas, size)),
            raster: state.raster,
            present: None,
            entry_save_count: canvas.save_count(),
            sb_pixel_count: 0,
            is_test_mode: false,
            composite: None,
            overlay_phase: false,
            frame_scale: 1.0,
            cache: state.cache,
            glyph_count: 0,
            fill_pixel_count: 0,
            swizzle_buf: state.swizzle_buf,
            image_cache: state.image_cache,
            gradient_cache: state.gradient_cache,
            effect_cache: state.effect_cache,
            shadow_cache: state.shadow_cache,
            rounded_coverage: super::rounded_coverage::RoundedCoverage::for_vector(),
            layers: Vec::new(),
            damage_clip_path: None,
            damage_pieces: (Vec::new(), 0),
            ink: None,
            hold_fills: true,
            took_full_clear_this_frame: false,
        }
    }
    #[cfg(feature = "pdf")]
    pub(crate) fn finish_pdf_page(&mut self) -> Result<(), &'static str> {
        self.vector.as_mut().expect("PDF constructor").finish()
    }

    /// Allocate (or reuse) a Skia raster `Surface` sized to `size_px`,
    /// take its `Canvas`, apply `scale(scale_factor, scale_factor)`, and
    /// return a painter that consumes `buffer` on `end_frame`.
    ///
    /// `size_px` is in **physical** pixels (not logical). `scale_factor`
    /// is the HiDPI scale (1.0 on non-Retina, 2.0 on Retina). The painter
    /// applies the scale once so widget code paints in logical pixels.
    ///
    /// ## Buffer ownership
    ///
    /// A `&'s mut softbuffer::Buffer<'_, D, W>`
    /// borrow would not work: softbuffer 0.4's `Buffer::present` takes `self` by value
    /// (consuming the buffer to release the GPU/IOSurface lock), so a
    /// `&mut Buffer` borrow can't reach the present call. We take the
    /// `Buffer` by value instead. The buffer's own lifetime `'s` is the
    /// borrow into the parent `softbuffer::Surface`, so this is
    /// observably equivalent: callers can't keep using the buffer after
    /// `end_frame` either way.
    ///
    /// ## Buffer length contract
    ///
    /// `buffer.len()` must equal `size_px.0 * size_px.1`. softbuffer's
    /// `Buffer::buffer_mut()` already enforces this — the caller must
    /// have called `surface.resize(width_px, height_px)` before
    /// `surface.buffer_mut()`. If the lengths disagree, `end_frame`'s
    /// blit short-circuits without presenting (avoids a panic that would
    /// tear down the event loop).
    // openapp-platform's present path reaches it through
    // `crate::__private::begin_frame`.
    pub(crate) fn begin_frame<D, W>(
        buffer: Buffer<'s, D, W>,
        size_px: (u32, u32),
        scale_factor: f32,
        clear_color: crate::Color,
    ) -> Self
    where
        D: HasDisplayHandle + 's,
        W: HasWindowHandle + 's,
    {
        // P2.1: default-config delegation. The pre-card production call
        // site at `crates/openapp-platform/src/app.rs:543` keeps working
        // unchanged — `begin_frame(buffer, size_px, scale_factor)` is
        // observably equivalent to the prior body, modulo the new
        // paint-cache field initialized to default capacity (256).
        //
        // **P3.3.1-fix1 (Class E #25 close).** `clear_color` is the
        // theme-sourced canvas-clear color the caller wants applied to
        // the fresh surface. Pre-fix this was hardcoded to `#F5F5F7`
        // regardless of theme, which broke dark-mode dashes because
        // the v0.1 default path (no partial-repaint env-var set)
        // never overwrote the constructor's clear. Callers now pass
        // `runtime.theme.background` so dark mode produces dark pixels.
        Self::with_cache_config(
            buffer,
            size_px,
            scale_factor,
            PaintCacheConfig::default(),
            clear_color,
        )
    }

    /// Construct a painter with an explicit [`PaintCacheConfig`].
    ///
    /// Callers that need a non-default cache capacity (e.g.
    /// the hit-ratio ship-gate test pinning capacity at 100 to keep
    /// the 100-widget hit-ratio assertion deterministic; the
    /// LRU-eviction test pinning at 8) construct via this entry point.
    /// Default callers keep using [`Self::begin_frame`].
    ///
    /// Mirrors [`Self::begin_frame`] in every respect except the cache
    /// configuration — see that method's docs for the buffer ownership
    /// contract, hi-DPI handling, and zero-sized window short-circuit.
    pub(crate) fn with_cache_config<D, W>(
        mut buffer: Buffer<'s, D, W>,
        size_px: (u32, u32),
        scale_factor: f32,
        cache_config: PaintCacheConfig,
        clear_color: crate::Color,
    ) -> Self
    where
        D: HasDisplayHandle + 's,
        W: HasWindowHandle + 's,
    {
        let (width_px, height_px) = size_px;
        let mut raster = RasterSurface::new();

        let entry_save_count = if let Some(surface) = raster.ensure(width_px, height_px) {
            let canvas = surface.canvas();
            // P3.9 — `canvas.clear()` moved out of the constructor into
            // `Runtime::paint` so the clear can be applied AFTER any
            // active damage clip (partial-repaint frames clear only
            // the damage region; the rest of the persistent
            // `RasterSurface` retains the previous frame's pixels).
            // Phase 1.x callers that bypass Runtime::paint (e.g. the
            // hello-window splash) get an uninitialized initial pixel
            // state on the FIRST frame; subsequent frames overwrite
            // it. To preserve byte-equality test pins on the first
            // frame, we still clear here for the fresh-surface case —
            // `with_cache_config` always allocates a fresh
            // `RasterSurface`, so the persistent-pixels argument does
            // not apply and the legacy clear-on-construction shape
            // remains correct.
            //
            // **P3.3.1-fix1 (Class E #25 close).** The clear color is
            // now caller-supplied via `clear_color`. Pre-fix this was
            // hardcoded to `#F5F5F7`, which broke dark mode: the v0.1
            // default path's full-canvas clear ALWAYS produced light-
            // theme background pixels regardless of `Runtime.theme`.
            // Caller (the platform `redraw` path) reads
            // `App::clear_color(window_id)` and passes the theme-
            // sourced background here.
            canvas.clear(skia_safe::Color::from_argb(
                clear_color.a(),
                clear_color.r(),
                clear_color.g(),
                clear_color.b(),
            ));
            // SA48 — every frame starts at the identity matrix. The
            // sibling `begin_frame_into` body keeps the same canvas
            // across frames via `WindowPainterState`'s persistent
            // `RasterSurface`, where any prior frame's `scale()` would
            // otherwise compound. `with_cache_config` here builds a
            // fresh `RasterSurface` so the bug does NOT surface in
            // production today, but the canvas-state-stability
            // invariant is identical for both constructors:
            // `reset_matrix()` + `scale()` makes it explicit and keeps
            // the two bodies symmetric per the SA48 defensive sibling
            // fix.
            canvas.reset_matrix();
            // Hi-DPI: widget code paints in logical px; physical px =
            // logical * scale.
            if (scale_factor - 1.0).abs() > f32::EPSILON {
                canvas.scale((scale_factor, scale_factor));
            }
            canvas.save_count()
        } else {
            // Zero-sized window — we still construct a painter so the
            // App::draw call goes through; end_frame will short-circuit.
            0
        };

        // Partial-repaint on-screen-black fix: this per-frame constructor
        // ALWAYS whole-canvas-clears a fresh surface above, so the
        // `ensure`-armed `needs_full_clear` flag is already satisfied.
        // Consume it so a later `clear_active_clip` on this painter does
        // not redundantly escape the damage clip for a backdrop fill the
        // unconditional clear already performed.
        let _ = raster.take_needs_full_clear();

        let sb_pixel_count = buffer.len();

        // Type-erase softbuffer's D, W via a FnOnce closure that
        // (a) writes the pre-swizzled u32 slice into the buffer,
        // (b) calls buffer.present() (consuming the buffer).
        //
        // **Phase 7 E7 (D4) — simplified softbuffer fallback.** Once Metal is
        // the default macOS backend, softbuffer is the best-effort fallback,
        // not the hot path. The dual-closure size-mismatch RE-FILL branch
        // (the old `else if src.len() >= buffer.len()` partial-prefix copy)
        // is CUT: `end_frame` now sizes the swizzle scratch LENGTH-EXACT to
        // the surface's real `width*height` per frame, so the source slice
        // handed here always matches `buffer.len()` on the steady-state path
        // and the mismatch re-fill is unreachable. The closure is the minimal
        // whole-buffer copy+present that PRESERVES the no-`age-0`-black
        // correctness (a whole-buffer `copy_from_slice` overwrites softbuffer's
        // freshly-zeroed buffer; never a partial sub-range write — the
        // buffer-age contract in `spec_softbuffer_present_age_contract.rs`).
        let present: PresentFn<'s> = Box::new(move |src: &[u32]| {
            if buffer.len() == src.len() {
                buffer.copy_from_slice(src);
                // Best-effort present, but never silent (Linux-port lplat-21):
                // warn once per process so a broken present path is visible.
                if let Err(e) = buffer.present() {
                    warn_softbuffer_once(&SOFTBUFFER_PRESENT_FAILED, || {
                        format!("softbuffer: present failed: {e}")
                    });
                }
            } else {
                // A surface that was never sized (X11 sends no initial
                // `Resized`) lands here; skipping the frame is correct, doing
                // it silently hid a black window (lplat-21).
                warn_softbuffer_once(&SOFTBUFFER_LEN_MISMATCH, || {
                    format!(
                        "softbuffer: frame skipped, surface buffer has {} pixels but \
                         the frame has {} (surface not sized to the window?)",
                        buffer.len(),
                        src.len()
                    )
                });
            }
        });

        // Phase 7 E7 (D4): the swizzle scratch starts EMPTY and is sized
        // LENGTH-EXACT to the surface's `width*height` in `end_frame` per
        // frame. The pre-E7 eager `vec![0; sb_pixel_count]` high-water-mark
        // reuse is CUT — the fallback is no longer the hot path.
        let swizzle_buf: Vec<u32> = Vec::new();
        Self {
            raster,
            present: Some(present),
            entry_save_count,
            sb_pixel_count,
            is_test_mode: false,

            composite: None,
            overlay_phase: false,
            frame_scale: scale_factor,
            cache: PaintCache::new(cache_config),
            glyph_count: 0,
            fill_pixel_count: 0,
            swizzle_buf,
            image_cache: ImageCache::default(),
            gradient_cache: GradientCache::new(GradientCache::DEFAULT_CAPACITY),
            effect_cache: EffectCache::new(EffectCache::DEFAULT_CAPACITY),
            shadow_cache: ShadowCache::new(ShadowCache::DEFAULT_BUDGET_BYTES),
            rounded_coverage: super::rounded_coverage::RoundedCoverage::new(),
            layers: Vec::new(),
            vector: None,
            damage_clip_path: None,
            damage_pieces: (Vec::new(), 0),
            ink: None,
            hold_fills: true,
            took_full_clear_this_frame: false,
        }
    }

    /// Cumulative cache hits since this painter was constructed.
    ///
    /// Surfaced `pub` for the paint-cache ship-gate tests (hit-ratio,
    /// LRU eviction, per-window scope isolation). Saturating
    /// at `u64::MAX` per the per-Painter `PaintCache`'s counter
    /// contract — the ship-gates sample after ≤9000 lookups, far
    /// below saturation.
    pub fn cache_hits(&self) -> u64 {
        self.cache.hits
    }

    /// Cumulative cache misses since this painter was constructed.
    ///
    /// Surfaced `pub` for the paint-cache ship-gate tests. Saturating at
    /// `u64::MAX`.
    pub fn cache_misses(&self) -> u64 {
        self.cache.misses
    }

    /// **Outcome-trace accessor.** Cumulative glyph count
    /// emitted by `draw_paragraph` since this painter was constructed.
    /// The widget runtime reads this before/after each `widget.paint()`
    /// call to attribute glyph emission to the per-widget
    /// `widget::paint` outcome-trace event.
    ///
    /// `glyph_count` is computed by `draw_paragraph` as
    /// `paragraph.glyph_count()` (the [`crate::Paragraph`] trait
    /// reports its own count; non-Skia or empty paragraphs report 0).
    ///
    /// Visibility: `pub` under `cfg(any(test, feature = "__test-support"))`
    /// per Q18 — the runtime-side outcome-trace augmentation lives in
    /// `openapp-widget`, which only consumes this in test/ship-gate
    /// paths today (production runtime uses an opaque `&mut dyn
    /// Painter` object that does not expose this counter; the trace
    /// recording happens via the cfg-gated runtime span attribution).
    #[cfg(any(test, feature = "__test-support"))]
    pub fn glyph_count_for_test(&self) -> u32 {
        self.glyph_count
    }

    /// Expose the per-painter `ImageCache`
    /// for the __test-support helpers
    /// [`crate::test_support::painter_has_draw_image_cached`] +
    /// [`crate::test_support::painter_has_gradient_cache_path`].
    ///
    /// The helpers consult `hit_count() + miss_count() > 0` to
    /// witness that the production `Painter::draw_image_cached` arm
    /// has run on this painter, rather than trusting a type-only
    /// `ImageCache::new(_)`. Visibility matches
    /// [`Self::glyph_count_for_test`] (__test-support feature only).
    #[cfg(any(test, feature = "__test-support"))]
    pub fn image_cache(&self) -> &ImageCache {
        &self.image_cache
    }

    /// Expose the per-painter `GradientCache`
    /// for the __test-support helpers. See [`Self::image_cache`].
    #[cfg(any(test, feature = "__test-support"))]
    pub fn gradient_cache(&self) -> &GradientCache {
        &self.gradient_cache
    }

    /// **C1** — expose the per-painter [`crate::EffectCache`] for the
    /// __test-support helpers + the runtime-effect ship-gate. See
    /// [`Self::gradient_cache`].
    #[cfg(any(test, feature = "__test-support"))]
    pub fn effect_cache(&self) -> &EffectCache {
        &self.effect_cache
    }

    /// **GAPS G73** — expose the per-painter [`crate::ShadowCache`] for the
    /// shadow-cache ship-gates. The `blur_build_count()` counter is the
    /// load-bearing witness: repeated `draw_shadow` calls of an unchanged
    /// shadow on ONE painter must leave it at 1 (the blur ran once). See
    /// [`Self::gradient_cache`].
    #[cfg(any(test, feature = "__test-support"))]
    pub fn shadow_cache(&self) -> &ShadowCache {
        &self.shadow_cache
    }

    /// **GAPS G73 __test-support** — run the UNCACHED (direct-Skia)
    /// `draw_shadow` path, bypassing the raster cache entirely. The
    /// pixel-identity witness renders one surface through this and another
    /// through the cached [`Painter::draw_shadow`], then asserts the two are
    /// byte-equal — proving the cached blit reproduces the exact pixels a
    /// fresh blur would.
    ///
    /// A rect / uniform-radius rounded rect under an axis-aligned uniform
    /// scale is the generated shadow built at FULL size (no template, no
    /// cache) and copied 1:1; any other shape is the direct image-filter draw.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn draw_shadow_uncached_for_test(&mut self, path: &Path, shadow: &Shadow) {
        let Some(surface) = self.raster.as_mut() else {
            return;
        };
        let Some(skia_path) = path.skia.as_ref() else {
            return;
        };
        let canvas = surface.canvas();
        let mut m = [0.0f32; 9];
        canvas.local_to_device_as_3x3().get_9(&mut m);
        let axis_aligned = m[1].abs() <= 1e-4
            && m[3].abs() <= 1e-4
            && (m[0] - m[4]).abs() <= 1e-4
            && m[0].is_finite()
            && m[0] > 0.0;
        if axis_aligned {
            let scale = m[0];
            let bounds = *skia_path.bounds();
            let split = |device: f32| {
                let whole = device.floor();
                let phase = ((device - whole) * 64.0).round() / 64.0;
                if phase >= 1.0 {
                    (whole + 1.0, 0.0)
                } else {
                    (whole, phase)
                }
            };
            let (anchor_x, phase_x) = split(m[2] + scale * bounds.left);
            let (anchor_y, phase_y) = split(m[5] + scale * bounds.top);
            if let Some(raster) = build_shadow_template(
                skia_path,
                shadow,
                scale,
                (phase_x, phase_y),
                (None, None),
                (0, 0),
            ) {
                let count = canvas.save();
                canvas.reset_matrix();
                canvas.draw_image(
                    &raster.image,
                    (
                        anchor_x + raster.origin_px.0 as f32,
                        anchor_y + raster.origin_px.1 as f32,
                    ),
                    Some(&skia_safe::Paint::default()),
                );
                canvas.restore_to_count(count);
                return;
            }
        }
        draw_shadow_direct(canvas, skia_path, shadow);
    }

    /// **Outcome-trace accessor.** Cumulative fill-pixel count
    /// since construction. Counted as `rect.area().ceil() as u64` for
    /// every `fill_*` / `draw_paragraph` invocation. The widget runtime
    /// reads this before/after each `widget.paint()` call to attribute
    /// per-widget pixel emission for the `widget::paint` outcome-trace
    /// event.
    ///
    /// Saturating at `u64::MAX`. Visibility per [`Self::glyph_count_for_test`].
    #[cfg(any(test, feature = "__test-support"))]
    pub fn fill_pixel_count_for_test(&self) -> u64 {
        self.fill_pixel_count
    }

    /// **Outcome-trace accessor.** Number of pixels in the
    /// painter's raster surface that differ from the canonical clear
    /// color (`#F5F5F7` per `Self::with_cache_config`).
    ///
    /// Computed lazily via `Surface::read_pixels` in canonical RGBA8
    /// layout (matching [`crate::test_support::golden`]'s readback
    /// path). Cost: O(width × height) per call; ~2ms on M1 for a
    /// 1280×720 surface. Used by `frame::complete` outcome-trace event
    /// emission in `openapp-widget::Runtime::paint`.
    ///
    /// Returns `(non_clear_pixel_count, total_pixel_count)`. If the
    /// surface readback fails (zero-sized window, alloc failure),
    /// returns `(0, 0)`.
    ///
    /// Visibility: `pub` under `cfg(any(test, feature = "__test-support"))`
    /// per Q18.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn non_clear_pixel_count_for_test(&mut self) -> (u64, u64) {
        let Some(surface) = self.raster.as_mut() else {
            return (0, 0);
        };
        let width_i32 = surface.width();
        let height_i32 = surface.height();
        if width_i32 <= 0 || height_i32 <= 0 {
            return (0, 0);
        }
        let width = width_i32 as usize;
        let height = height_i32 as usize;
        let row_bytes = width * 4;
        let mut rgba = vec![0u8; height * row_bytes];
        let info = skia_safe::ImageInfo::new(
            (width_i32, height_i32),
            skia_safe::ColorType::RGBA8888,
            skia_safe::AlphaType::Premul,
            None,
        );
        let read_ok = surface.read_pixels(&info, &mut rgba, row_bytes, (0, 0));
        if !read_ok {
            return (0, 0);
        }
        // Canonical clear color is #F5F5F7 (light-mode background per
        // SA29 + `with_cache_config`). With a tolerance of ±2 per
        // channel to absorb sRGB rounding, any pixel differing from
        // that target counts as "non-clear" (i.e. has rendered
        // content).
        let target_r = 0xF5_u8;
        let target_g = 0xF5_u8;
        let target_b = 0xF7_u8;
        let total = (width as u64) * (height as u64);
        let mut non_clear: u64 = 0;
        for px in rgba.chunks_exact(4) {
            let dr = px[0].abs_diff(target_r);
            let dg = px[1].abs_diff(target_g);
            let db = px[2].abs_diff(target_b);
            if dr > 2 || dg > 2 || db > 2 {
                non_clear += 1;
            }
        }
        (non_clear, total)
    }

    // P1.9.3: the inherent `draw_paragraph_cached` body has been
    // promoted to a `Painter` trait override at the bottom of this
    // file. Production callers (`Text::paint`, `Button::paint`)
    // reach it through the trait dispatch path. The historic
    // "NOT a `Painter` trait method by design" rationale (P2.1
    // shipped pre-wired) was correct at the time but actively
    // misleading post-P1.9.3: the trait method is the production
    // entry point, the inherent method would now be the duplicate.

    /// Test-only constructor: build a painter that paints into a caller-
    /// supplied Skia raster surface, bypassing softbuffer entirely.
    ///
    /// Visibility: `pub(crate)` under
    /// `cfg(any(test, feature = "__test-support"))` per Q18 (the
    /// __test-support exemption — see [`crate::test_support`]). Consumed
    /// by the in-crate unit test
    /// `skia::painter::tests::skia_painter_renders_solid_red_rect` and
    /// by the golden-image self-test
    /// `test_support::golden::tests::golden_harness_passes_for_known_input`.
    /// Production code goes through [`SkiaPainter::begin_frame`].
    #[cfg(any(test, feature = "__test-support"))]
    pub(crate) fn for_test(surface: skia_safe::Surface) -> Self {
        // P2.1: default-config delegation. Same shape as `begin_frame`
        // / `with_cache_config` — keeps the tests' construction path
        // ergonomic while still seeding the per-Painter cache.
        Self::for_test_with_cache_config(surface, PaintCacheConfig::default())
    }

    /// Test-only constructor with explicit cache config. Mirrors
    /// [`Self::for_test`] in every respect except the cache size.
    /// Consumed by `cache::tests::*` and the paint-cache ship-gate
    /// ship-gate test bodies that need a non-default capacity (e.g.
    /// [`PaintCacheConfig::with_capacity(8)`]).
    #[cfg(any(test, feature = "__test-support"))]
    pub(crate) fn for_test_with_cache_config(
        surface: skia_safe::Surface,
        cache_config: PaintCacheConfig,
    ) -> Self {
        let mut raster = RasterSurface::with_existing(surface);
        let entry_save_count = raster.as_mut().map_or(0, |s| s.canvas().save_count());
        Self {
            raster,
            present: None,
            entry_save_count,
            sb_pixel_count: 0,
            is_test_mode: true,

            composite: None,
            overlay_phase: false,
            frame_scale: 1.0,
            cache: PaintCache::new(cache_config),
            glyph_count: 0,
            fill_pixel_count: 0,
            swizzle_buf: Vec::new(),
            image_cache: ImageCache::default(),
            gradient_cache: GradientCache::new(GradientCache::DEFAULT_CAPACITY),
            effect_cache: EffectCache::new(EffectCache::DEFAULT_CAPACITY),
            shadow_cache: ShadowCache::new(ShadowCache::DEFAULT_BUDGET_BYTES),
            rounded_coverage: super::rounded_coverage::RoundedCoverage::new(),
            layers: Vec::new(),
            vector: None,
            damage_clip_path: None,
            damage_pieces: (Vec::new(), 0),
            ink: None,
            hold_fills: true,
            took_full_clear_this_frame: false,
        }
    }

    /// Flush Skia to its raster pixel buffer, swizzle BGRA → 0x00RRGGBB
    /// into the softbuffer u32 slice, then call
    /// [`softbuffer::Buffer::present`].
    ///
    /// Takes `&mut self` rather than `self`. The consume-once-per-frame
    /// safety invariant for the `present` closure is preserved by
    /// [`Option::take`] on the field — calling `end_frame` twice on
    /// the same painter without an intervening `begin_frame_into` is
    /// a no-op rather than a panic. This unlocks the per-window
    /// persistent painter pattern used by [`Self::begin_frame_into`].
    ///
    /// Errors during present are silenced at this layer;
    /// openapp-platform's redraw path supplies the user-visible
    /// logging.
    fn finish_frame_state(&mut self) -> (usize, usize, bool) {
        SkiaTarget::settle_fills(self);
        let had_layers = !self.layers.is_empty();
        self.layers.clear();
        let entry = self.entry_save_count;
        let expected = entry + usize::from(self.rounded_coverage.frame_checkpoint(entry));
        let depth = if let Some(canvas) = SkiaTarget::canvas(self) {
            let depth = canvas.save_count();
            canvas.restore_to_count(entry);
            depth
        } else {
            0
        };
        // Release reservations only after native restoration, even when a
        // failed paint left an unfinished private layer to be discarded.
        self.rounded_coverage.finish_clips();
        (depth, expected, had_layers)
    }
    /// Restore this frame's native state, release scoped coverage and present.
    pub fn end_frame(&mut self) {
        let (depth, expected, had_layers) = self.finish_frame_state();
        if self.is_test_mode {
            return;
        }
        debug_assert!(!had_layers && depth==expected,"save/layer imbalance at end_frame: depth={depth} expected={expected} layers={had_layers}");

        // SA32-DIAG: env-gated frame dump for diagnosing production text-
        // rendering bug. When `OPENAPP_DUMP_FRAME=/tmp/foo.png` is set,
        // write the Skia surface as PNG before presenting. Used to inspect
        // whether paragraph paint is producing visible glyphs in
        // production (vs the test golden path which works). Strip after
        // SA32 lands.
        //
        // P1.10.1 A1 extension: when `OPENAPP_DUMP_FRAME_NUMBERED=1` is
        // ALSO set, the dump path is suffixed with `.frame.{N}.png`
        // where N is a process-global per-painter monotonically-
        // increasing frame counter starting at 1. This lets the A1
        // first-frame-matches-steady-state seam test capture frame 1
        // and frame 10 separately from a single subprocess invocation.
        // Without the suffix, every frame overwrites the same file
        // (the SA32-DIAG semantics; preserved for backward compat).
        // w5-139: an engaged frame PRESENTS its composite (the store blitted
        // over, then the overlays); the store keeps the tree only.
        let presented = if self.overlay_phase {
            self.composite.as_mut().and_then(RasterSurface::as_mut)
        } else {
            self.raster.as_mut()
        };
        if let Some(surface) = presented {
            // Raster path: no GPU context needed for the readback (the ONE shared
            // dump path both backends route through — p7h CRITIC).
            dump_frame_if_env(surface);
        }

        // Run the present closure if we have a surface AND the slice is
        // non-empty. Zero-sized windows skip presenting.
        if self.sb_pixel_count == 0 {
            // Even on zero-size, drop any stashed present closure.
            let _ = self.present.take();
            return;
        }
        let presented = if self.overlay_phase {
            self.composite.as_mut().and_then(RasterSurface::as_mut)
        } else {
            self.raster.as_mut()
        };
        if let (Some(surface), Some(present)) = (presented, self.present.take()) {
            // **Phase 7 E7 (D4) — dead-simple raster→present fallback.** The
            // pre-E7 path reused a persistent high-water-mark `swizzle_buf`
            // sized to `sb_pixel_count` and carried a size-mismatch re-derive
            // harness to recover from a `dst.len() != width*height` reject on a
            // resize/scale race. Both are CUT (the optimization, not the
            // correctness): softbuffer is no longer the hot path, so the
            // swizzle scratch is sized LENGTH-EXACT to the surface's real
            // `width*height` each frame. Because the destination always equals
            // the surface dimensions, `surface_to_u32_slice` cannot take its
            // length-reject branch (blit.rs:94) on the present path — so the
            // mismatch re-derive it existed to recover from is unreachable, and
            // the no-`age-0`-black correctness is carried by the length-exact
            // whole-surface swizzle alone. The present closure then does a
            // single whole-buffer copy+present (no partial sub-range write — the
            // buffer-age contract in `spec_softbuffer_present_age_contract.rs`).
            let surface_px = {
                let w = surface.width().max(0) as usize;
                let h = surface.height().max(0) as usize;
                w.saturating_mul(h)
            };
            // Length-exact, per-frame (no retained high-water-mark capacity).
            self.swizzle_buf.resize(surface_px, 0);
            let _ = blit::surface_to_u32_slice(surface, &mut self.swizzle_buf);
            // If the surface read itself failed, `swizzle_buf` keeps the prior
            // frame's pixels; presenting it is strictly better than a
            // guaranteed-black dropped frame.
            //
            // **p7h-02 (E7 size-mismatch black-frame recovery).** The present
            // closure only writes the softbuffer destination when its captured
            // `buffer.len()` matches the source length (the whole-buffer-write
            // gate `buffer.len() == src.len()`). The swizzle above is sized to
            // the surface's real `width*height`, but the softbuffer buffer's
            // length is `self.sb_pixel_count` — the length captured at
            // `begin_frame_into`/`with_cache_config` from the LAST
            // `surface.resize()`. On a resize/scale-factor RACE frame the
            // redraw reads the new `inner_size` (surface ensured to the new px)
            // BEFORE the matching `Resized` arm has run `surface.resize()`, so
            // `surface_px (new) != sb_pixel_count (old)`. Handing the
            // `surface_px`-length swizzle straight to the closure would FAIL its
            // length gate → the copy is SKIPPED → softbuffer's freshly-zeroed
            // (age-0) buffer presents as `0x00000000` = OPAQUE BLACK through the
            // XRGB CALayer. Build the source LENGTH-EXACT to the captured
            // softbuffer buffer (`sb_pixel_count`) so the closure's gate always
            // fires and a whole-buffer non-black write always happens — the
            // no-`age-0`-black guarantee, restored without reintroducing the
            // dual-closure re-fill harness E7 cut. The whole-buffer-write
            // contract (`spec_softbuffer_present_age_contract.rs`) is preserved:
            // this is a single whole-`Vec` copy, never a partial sub-range
            // write into the destination.
            self.swizzle_buf =
                Self::present_source_for_buffer(&self.swizzle_buf, self.sb_pixel_count);
            dump_present_if_env(
                (
                    surface.width().max(0) as u32,
                    surface.height().max(0) as u32,
                ),
                &self.swizzle_buf,
            );
            present(&self.swizzle_buf);
        }
    }

    /// Build the LENGTH-EXACT, fully-non-black source slice the softbuffer
    /// present closure receives, given the whole-surface `swizzled` pixels and
    /// the captured softbuffer destination length `buffer_len`
    /// (`self.sb_pixel_count`).
    ///
    /// **Size-mismatch black-frame recovery (the single decision
    /// site `end_frame` routes through).** The two production `present`
    /// closures write the destination only when `buffer.len() == src.len()`
    /// (the whole-buffer-write gate that keeps the buffer-age contract in
    /// `spec_softbuffer_present_age_contract.rs` GREEN). On a resize/scale-factor
    /// RACE frame the swizzle is sized to the surface's real `width*height`
    /// while the softbuffer buffer is still the OLD `buffer_len`, so a
    /// `surface_px`-length swizzle would miss the gate and the closure would
    /// present softbuffer's freshly-zeroed (age-0) buffer = OPAQUE BLACK. This
    /// returns a `buffer_len`-length source — the overlap of the real swizzle
    /// padded (when the buffer is larger than the surface) with a REAL,
    /// non-black surface pixel — so the closure's gate always fires and the
    /// whole softbuffer buffer is overwritten with real pixels (no surviving
    /// `0x00000000` age-0 black). It is band-aid-immune: dropping the swizzle,
    /// swapping the BGRA→RGB channels, returning a wrong length, or leaving an
    /// age-0 tail all flip the regression witness RED.
    ///
    /// The steady-state fast path (`buffer_len == swizzled.len()`) returns the
    /// swizzle verbatim, so this is a zero-cost identity copy on every
    /// non-race frame.
    pub(crate) fn present_source_for_buffer(swizzled: &[u32], buffer_len: usize) -> Vec<u32> {
        if buffer_len == 0 {
            return Vec::new();
        }
        // Steady state (no race): the swizzle is already length-exact.
        if swizzled.len() == buffer_len {
            return swizzled.to_vec();
        }
        if swizzled.is_empty() {
            // No real surface pixels exist (zero-sized surface). There is
            // nothing to recover; the caller's `sb_pixel_count == 0` /
            // zero-size present-skip normally precludes reaching here.
            return vec![0u32; buffer_len];
        }
        // Race recovery: build a whole, length-exact, non-black source. Copy
        // the real overlap; if the destination buffer is LARGER than the
        // surface, pad the tail with a real (non-black) surface pixel rather
        // than the age-0 black it would otherwise carry.
        let pad = swizzled[swizzled.len() - 1];
        let mut out = vec![pad; buffer_len];
        let overlap = buffer_len.min(swizzled.len());
        out[..overlap].copy_from_slice(&swizzled[..overlap]);
        out
    }

    /// Construct a transient per-frame
    /// [`SkiaPainter`] borrowing a persistent [`WindowPainterState`].
    ///
    /// This is the production redraw path's painter constructor.
    /// It pairs with the per-window
    /// `Option<WindowPainterState>` field on the platform's
    /// `OwnedWindow`: each frame's redraw constructs a fresh
    /// [`SkiaPainter<'s>`] that borrows the persistent state, runs
    /// user paint code, and consumes the buffer on `end_frame`.
    /// The persistent state survives across frames, preserving:
    /// - The per-window paint-cache LRU — the paragraph cache that
    ///   turns Text/Button steady-state paints into hashmap lookups
    ///   (the load-bearing paint-cache optimization).
    /// - The cached Skia raster surface (same-size frames reuse the
    ///   underlying allocation; see `RasterSurface` in
    ///   `openapp-paint::skia`).
    /// - The pre-allocated swizzle scratch buffer (resized only on
    ///   physical-size change).
    /// - Cumulative `cache_hits` / `cache_misses` counters.
    ///
    /// Per-frame state (the `present` closure, `entry_save_count`,
    /// `sb_pixel_count`, `is_test_mode = false`) is fresh on each
    /// call. The frame-counter accumulators (`glyph_count`,
    /// `fill_pixel_count`) reset to `0` per frame on the painter
    /// itself; lifetime cumulative counters move onto
    /// `WindowPainterState`.
    ///
    /// **Backward compat.** [`Self::begin_frame`] keeps working
    /// unchanged — that constructor builds a fresh painter every
    /// frame with its own owned raster + cache. The paint-cache ship-gate
    /// tests that retain a single painter via the __test-support
    /// `for_test_with_cache_config` constructor are unaffected.
    ///
    /// **Why `&'s mut WindowPainterState` not `&mut`?** The painter's
    /// `'s` lifetime parameter must match the buffer's borrow
    /// lifetime; the state borrow shares that lifetime via the
    /// rebinding from `'_` to `'s` performed by the call site. The
    /// state outlives the per-frame painter — that's the load-bearing
    /// invariant.
    ///
    /// **Per-frame identity-matrix invariant.** Every
    /// frame starts with the canvas matrix at identity, then applies
    /// `scale(scale_factor, scale_factor)` once for Hi-DPI. The body
    /// calls `canvas.reset_matrix()` immediately before the scale to
    /// make this contract explicit. The cached surface lives on
    /// `WindowPainterState` for allocation amortization, so its canvas
    /// keeps the previous frame's matrix; without the reset
    /// `scale()` would compound across
    /// frames (frame 0 = 2x, frame N = 2^(N+1)), zooming widget
    /// content into the top-left. `end_frame`'s
    /// `restore_to_count(entry_save_count)` does NOT undo the
    /// frame's own scale: the snapshot was taken AFTER scale, so the
    /// scaled matrix lives at that save-depth and survives
    /// restoration. The explicit `reset_matrix()` is the canonical
    /// fix and the contract every future canvas-state-mutating
    /// constructor (e.g. `with_cache_config`) must honor.
    pub(crate) fn begin_frame_into<D, W>(
        mut state: WindowPainterState,
        mut buffer: Buffer<'s, D, W>,
        size_px: (u32, u32),
        scale_factor: f32,
        clear_color: crate::Color,
    ) -> Self
    where
        D: HasDisplayHandle + 's,
        W: HasWindowHandle + 's,
    {
        let (width_px, height_px) = size_px;

        let sb_pixel_count = buffer.len();
        // Phase 7 E7 (D4): the pre-E7 path re-synced the persistent
        // high-water-mark `swizzle_buf` to `sb_pixel_count` here so the reused
        // scratch stayed sized across frames. That reuse is CUT — `end_frame`
        // now sizes the scratch LENGTH-EXACT to the surface per frame, so no
        // begin-frame resync is needed.

        // **Partial-repaint on-screen-black fix (PRIMARY).** A fresh /
        // just-reallocated `RasterSurface` is zero-init transparent-black.
        // Under engaged partial repaint the conditional whole-canvas clear
        // below is suppressed and `Runtime::paint`'s deferred clear is
        // restricted to the damage rect — so the off-damage region of a
        // fresh surface stays `(0,0,0,0)`, which the alpha-dropping present
        // swizzle (`blit.rs:113-118`) renders as OPAQUE BLACK on screen.
        //
        // `ensure` ARMS the surface's one-shot `needs_full_clear` flag when
        // it (re)allocates, so the consume MUST happen after `ensure` runs.
        // We allocate first (a no-op-on-same-size `ensure`), then consume
        // the arm OUTSIDE the partial-repaint gate so the FIRST frame on a
        // fresh/realloc'd surface always establishes a full opaque
        // backdrop; steady-state same-size frames (flag not re-armed) keep
        // the partial-repaint behavior unchanged. This read is INDEPENDENT
        // of the `partial_repaint_engaged()` gate — it is a per-surface
        // lifecycle arm, not a second copy of the engagement decision — so
        // the two-gate single-source contract (architectural_debt Entry 19)
        // is untouched.
        let has_surface = state.raster.ensure(width_px, height_px).is_some();
        let force_full_clear = state.raster.take_needs_full_clear();
        let entry_save_count = if has_surface {
            // Re-borrow the just-ensured surface (the borrow above was
            // dropped so we could consume the per-surface clear flag).
            let surface = state
                .raster
                .as_mut()
                .expect("surface was just ensured present");
            let canvas = surface.canvas();
            // P3.9 — clear is conditional. Partial repaint is now ON by
            // default (opt-out; `OPENAPP_DAMAGE_RECT_PARTIAL_REPAINT=0`
            // disables). When engaged (the default), the clear is
            // DEFERRED to `Runtime::paint`'s post-multi-clip call site so
            // it is restricted to the damage region — the rest of the
            // persistent `RasterSurface` retains the previous frame's
            // pixels. When DISABLED (`=0`), the clear runs here as before
            // (whole-canvas) so callers that bypass `Runtime::paint`
            // (and the visual golden tests) see the canonical background.
            // Single source of truth for the opt-out gate (default-on;
            // "0" disables) — shared with `Runtime::paint` so the two
            // sites cannot diverge (architectural_debt Entry 19).
            let partial_repaint = crate::damage::partial_repaint_engaged();
            if !partial_repaint || force_full_clear {
                // **P3.3.1-fix1 (Class E #25 close).** Clear color is now
                // caller-supplied. Pre-fix this hardcoded `#F5F5F7`
                // (light-theme background) — under the v0.1 default
                // path (no `OPENAPP_DAMAGE_RECT_PARTIAL_REPAINT=1`), the
                // theme-sourced `clear_active_clip` at `runtime.rs:3045`
                // never fired, so dark-mode toggles produced light-
                // theme background pixels regardless of the cascaded
                // `Runtime.theme`. Caller (the platform `redraw` path)
                // now passes `App::clear_color(window_id)` which the
                // `WidgetApp` impl sources from `Runtime.theme.background`.
                canvas.clear(skia_safe::Color::from_argb(
                    clear_color.a(),
                    clear_color.r(),
                    clear_color.g(),
                    clear_color.b(),
                ));
            }
            // SA48 — every frame starts at the identity matrix. Since
            // P1.9.3 QW2 promoted the cached `RasterSurface` onto
            // `WindowPainterState`, the underlying `skia::Canvas`
            // persists across frames — so does its current transform.
            // Without this `reset_matrix()` call the `scale()` below
            // compounds every frame (frame 0 = 2x, frame 1 = 4x,
            // frame N = 2^(N+1)), zooming widget content into the top
            // -left until pixels become unreadable. `restore_to_count`
            // in `end_frame` restores save state but cannot undo the
            // frame's own scale — the snapshot was taken AFTER scale,
            // so restoring to that depth preserves the scaled matrix.
            // Make the per-frame identity-matrix invariant explicit.
            canvas.reset_matrix();
            // Hi-DPI: widget code paints in logical px; physical px =
            // logical * scale.
            if (scale_factor - 1.0).abs() > f32::EPSILON {
                canvas.scale((scale_factor, scale_factor));
            }
            canvas.save_count()
        } else {
            0
        };

        // Type-erase softbuffer's D, W via a FnOnce closure.
        //
        // **Phase 7 E7 (D4) — simplified softbuffer fallback.** Mirrors the
        // `with_cache_config` present closure: the dual-closure size-mismatch
        // RE-FILL branch is CUT. `end_frame` sizes the swizzle scratch
        // LENGTH-EXACT to the surface's `width*height` per frame, so the source
        // slice always matches `buffer.len()` on the steady-state path and the
        // mismatch re-fill is unreachable. The minimal whole-buffer copy+present
        // PRESERVES the no-`age-0`-black correctness (a whole-buffer
        // `copy_from_slice` overwrites softbuffer's freshly-zeroed buffer; never
        // a partial sub-range write — the buffer-age contract in
        // `spec_softbuffer_present_age_contract.rs`).
        let present: PresentFn<'s> = Box::new(move |src: &[u32]| {
            if buffer.len() == src.len() {
                buffer.copy_from_slice(src);
                let _ = buffer.present();
            }
        });

        Self {
            raster: state.raster,
            present: Some(present),
            entry_save_count,
            sb_pixel_count,
            is_test_mode: false,

            composite: Some(state.composite),
            overlay_phase: false,
            frame_scale: scale_factor,
            cache: state.cache,
            glyph_count: 0,
            fill_pixel_count: 0,
            swizzle_buf: state.swizzle_buf,
            image_cache: state.image_cache,
            gradient_cache: state.gradient_cache,
            effect_cache: state.effect_cache,
            shadow_cache: state.shadow_cache,
            rounded_coverage: state.rounded_coverage,
            layers: Vec::new(),
            vector: None,
            damage_clip_path: None,
            damage_pieces: (Vec::new(), 0),
            ink: None,
            hold_fills: true,
            took_full_clear_this_frame: force_full_clear,
        }
    }

    /// Test support: softbuffer-free analogue of
    /// `Self::begin_frame_into` used by the seam regression test
    /// `tests/seam_painter_cross_frame_matrix_stability.rs`. Mirrors
    /// the production canvas-state init step-for-step (raster ensure
    /// → clear → `reset_matrix` → conditional `scale`), bypassing the
    /// per-frame `softbuffer::Buffer` borrow that a test cannot
    /// construct in-process.
    ///
    /// **Why this lives next to the production constructor.** Both
    /// bodies execute the same canvas-state init logic via this file
    /// — extracting that logic to a shared private helper would have
    /// surfaced a third call site (the helper) and obscured the
    /// 1-line production fix. Instead this __test-support entry point
    /// is structurally aligned with `begin_frame_into`'s init block
    /// (line numbers within ±20); when the production body changes
    /// shape (e.g. GPU paint), this method must mirror the
    /// change or the seam test stops covering the production seam.
    ///
    /// `present` is `None`; `is_test_mode = true` so `end_frame`
    /// short-circuits without attempting a softbuffer present. The
    /// returned painter is otherwise identical to the production
    /// counterpart and supports the full `Painter` trait surface for
    /// any downstream test that wants to drive draws.
    ///
    /// Foreign-type discipline: `WindowPainterState` is internal
    /// `pub`; the `__sa48_` prefix marks this method as off-limits
    /// for stable callers (anti-pattern #2 carrier).
    #[cfg(any(test, feature = "__test-support"))]
    pub fn __sa48_begin_frame_into_for_test(
        mut state: WindowPainterState,
        size_px: (u32, u32),
        scale_factor: f32,
    ) -> SkiaPainter<'static> {
        let (width_px, height_px) = size_px;

        let entry_save_count = if let Some(surface) = state.raster.ensure(width_px, height_px) {
            let canvas = surface.canvas();
            // P3.9 — clear deferred to caller / `Runtime::paint`; see
            // `begin_frame_into` rustdoc for rationale. The SA48
            // canvas-state-stability invariant (cross-frame matrix
            // stability) is independent of the clear shape and
            // remains tested by the seam regression test.
            //
            // SA48 — every frame starts at the identity matrix.
            // Mirrors `begin_frame_into`'s body verbatim (load-bearing
            // for the seam regression test).
            canvas.reset_matrix();
            if (scale_factor - 1.0).abs() > f32::EPSILON {
                canvas.scale((scale_factor, scale_factor));
            }
            canvas.save_count()
        } else {
            0
        };

        SkiaPainter {
            raster: state.raster,
            present: None,
            entry_save_count,
            sb_pixel_count: 0,
            is_test_mode: true,

            composite: Some(state.composite),
            overlay_phase: false,
            frame_scale: scale_factor,
            cache: state.cache,
            glyph_count: 0,
            fill_pixel_count: 0,
            swizzle_buf: state.swizzle_buf,
            image_cache: state.image_cache,
            gradient_cache: state.gradient_cache,
            effect_cache: state.effect_cache,
            shadow_cache: state.shadow_cache,
            rounded_coverage: state.rounded_coverage,
            layers: Vec::new(),
            vector: None,
            damage_clip_path: None,
            damage_pieces: (Vec::new(), 0),
            ink: None,
            hold_fills: true,
            took_full_clear_this_frame: false,
        }
    }

    /// **Headless harness surface lifecycle** — the
    /// softbuffer-free, PERSISTENT-STATE analogue of
    /// `Self::begin_frame_into` for the headless harness. Unlike
    /// `Self::for_test` (which wraps a bare surface via
    /// `RasterSurface::with_existing`, arming `needs_full_clear` on
    /// EVERY call — so every headless frame full-clears), this consumes
    /// a persistent [`WindowPainterState`] whose `RasterSurface`
    /// survives across ticks. It therefore reproduces production's
    /// arm-once lifecycle: `ensure` arms `needs_full_clear` only on a
    /// (re)allocation, and `take_needs_full_clear` consumes it once — so
    /// the FIRST frame (and any post-resize frame) full-clears, while
    /// steady-state same-size ticks retain the persistent surface's
    /// prior pixels and let partial repaint engage.
    ///
    /// The clear + matrix init MIRRORS `Self::begin_frame_into`
    /// step-for-step (the same `ensure` → `take_needs_full_clear` →
    /// conditional whole-canvas clear under the `!partial_repaint ||
    /// force_full_clear` gate → `reset_matrix` → conditional `scale`).
    /// The `WindowPainterState` must be reclaimed with
    /// [`Self::end_test_frame_into`] (NOT `into_test_surface`) so the
    /// `RasterSurface` — and its now-consumed `needs_full_clear` state
    /// — persists to the next tick.
    ///
    /// Foreign-type discipline: `Color` is a crate type; `size_px` /
    /// `scale_factor` are plain scalars — no `skia_safe` leak.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn begin_test_frame_into(
        mut state: WindowPainterState,
        size_px: (u32, u32),
        scale_factor: f32,
        clear_color: crate::Color,
    ) -> SkiaPainter<'static> {
        let (width_px, height_px) = size_px;

        // Mirror `begin_frame_into`: `ensure` (arms the one-shot
        // `needs_full_clear` on realloc), THEN consume the arm OUTSIDE
        // the partial-repaint gate so the first frame on a fresh/realloc'd
        // surface always establishes a full opaque backdrop while
        // steady-state same-size frames (flag not re-armed) keep the
        // partial-repaint behavior. The consume must happen after `ensure`.
        let has_surface = state.raster.ensure(width_px, height_px).is_some();
        let force_full_clear = state.raster.take_needs_full_clear();
        let entry_save_count = if has_surface {
            let surface = state
                .raster
                .as_mut()
                .expect("surface was just ensured present");
            let canvas = surface.canvas();
            // Single source of truth for the opt-out gate (default-on;
            // "0" disables) — shared with `begin_frame_into` /
            // `Runtime::paint` so the sites cannot diverge
            // (architectural_debt Entry 19). Read INLINE (not bound to a
            // `let`) so the two-gate single-source guard
            // (`spec_two_gate_single_source_guard.rs`), which asserts
            // EXACTLY ONE `let ... = crate::damage::partial_repaint_engaged()`
            // binding in this file, keeps matching only the PRODUCTION
            // `begin_frame_into` gate — this __test-support sibling reads the
            // same source without adding a second such binding.
            if !crate::damage::partial_repaint_engaged() || force_full_clear {
                canvas.clear(skia_safe::Color::from_argb(
                    clear_color.a(),
                    clear_color.r(),
                    clear_color.g(),
                    clear_color.b(),
                ));
            }
            // SA48 — every frame starts at the identity matrix (the
            // canvas persists across ticks on the retained surface, so a
            // bare `scale` would compound). Mirrors `begin_frame_into`.
            canvas.reset_matrix();
            if (scale_factor - 1.0).abs() > f32::EPSILON {
                canvas.scale((scale_factor, scale_factor));
            }
            canvas.save_count()
        } else {
            0
        };

        SkiaPainter {
            raster: state.raster,
            present: None,
            entry_save_count,
            sb_pixel_count: 0,
            is_test_mode: true,
            cache: state.cache,
            glyph_count: 0,
            fill_pixel_count: 0,
            swizzle_buf: state.swizzle_buf,
            image_cache: state.image_cache,
            gradient_cache: state.gradient_cache,
            effect_cache: state.effect_cache,
            shadow_cache: state.shadow_cache,
            rounded_coverage: state.rounded_coverage,
            layers: Vec::new(),
            vector: None,
            damage_clip_path: None,
            damage_pieces: (Vec::new(), 0),
            ink: None,
            hold_fills: true,
            // Record whether THIS frame consumed the full-clear arm so
            // `end_test_frame_into` can surface it on the reclaimed state
            // (the partial-repaint engagement discriminator).
            took_full_clear_this_frame: force_full_clear,
            // 7.2-glass G1/G2: single-target raster never engages the
            // overlay phase (mirrors every other raster constructor).
            composite: Some(state.composite),
            overlay_phase: false,
            frame_scale: scale_factor,
        }
    }

    /// **Headless harness surface lifecycle** — reclaim the
    /// persistent [`WindowPainterState`] from a painter built via
    /// [`Self::begin_test_frame_into`], so the `RasterSurface` (with
    /// its now-consumed `needs_full_clear` arm) and the caches survive
    /// to the next tick. The softbuffer-free analogue of
    /// [`Self::end_frame_back_into`]; carries the full-clear
    /// observability flag onto the state.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn end_test_frame_into(mut self) -> WindowPainterState {
        self.finish_frame_state();
        debug_assert!(
            self.is_test_mode,
            "end_test_frame_into requires a test-mode painter (built via \
             begin_test_frame_into)"
        );
        let took_full_clear = self.took_full_clear_this_frame;
        WindowPainterState {
            raster: self.raster,
            cache: self.cache,
            swizzle_buf: self.swizzle_buf,
            glyph_count_lifetime: 0,
            fill_pixel_count_lifetime: 0,
            image_cache: self.image_cache,
            gradient_cache: self.gradient_cache,
            effect_cache: self.effect_cache,
            shadow_cache: self.shadow_cache,
            rounded_coverage: self.rounded_coverage,
            took_full_clear_last_frame: took_full_clear,
            composite: kept_composite(self.composite, self.overlay_phase),
            #[cfg(any(test, feature = "__test-support"))]
            last_frame_composited: self.overlay_phase,
        }
    }

    /// Test support: read the canvas's current
    /// local-to-device transform as a 9-element row-major
    /// `[scaleX, skewX, transX, skewY, scaleY, transY, persp0,
    /// persp1, persp2]` array.
    ///
    /// Returns `None` when the painter has no allocated raster surface
    /// (zero-size construction path). Used by the seam regression
    /// test to assert cross-frame matrix stability after
    /// [`Self::__sa48_begin_frame_into_for_test`] is called repeatedly
    /// against the same `WindowPainterState`.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn __sa48_canvas_matrix_m9_for_test(&mut self) -> Option<[f32; 9]> {
        let surface = self.raster.as_mut()?;
        let canvas = surface.canvas();
        let m = canvas.local_to_device_as_3x3();
        let mut buf = [0.0f32; 9];
        m.get_9(&mut buf);
        Some(buf)
    }

    /// Test support: read the canvas's current
    /// `save_count()`. Used by the cross-frame save-stack-depth
    /// stability test to assert the entry-state save count is byte-
    /// equal across consecutive `begin_frame_into` invocations.
    ///
    /// Pairs with [`Self::__sa48_begin_frame_into_for_test`] in the
    /// same foreign-type discipline:
    /// the `__p1_10_1_` prefix marks this method as off-limits for
    /// stable callers; the only return surface is `usize`, which has
    /// no foreign-type leak.
    ///
    /// Returns `0` when the painter has no allocated raster surface
    /// (zero-size construction path) — matches the no-surface branch
    /// of [`Self::__sa48_begin_frame_into_for_test`]'s `entry_save_count`
    /// computation, so cross-frame equality assertions still hold on
    /// degenerate (zero-size) windows.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn __p1_10_1_save_count_for_test(&mut self) -> usize {
        SkiaTarget::canvas(self).map_or(0, |canvas| canvas.save_count())
    }

    /// Test support: read the canvas's current local
    /// clip bounds as `[left, top, right, bottom]` in logical
    /// coordinates. Returns `None` when the clip is empty / unset
    /// (the canonical "no clip applied" state — equivalent to a clip
    /// that covers the whole surface). Used by the cross-frame clip-
    /// stack stability test to assert no clip leaks across
    /// consecutive `begin_frame_into` invocations.
    ///
    /// Skia's [`local_clip_bounds`][lc] returns the clip transformed
    /// by the inverse matrix; on a fresh-from-`begin_frame_into`
    /// canvas (matrix = identity * scale, no `clip_*` calls yet),
    /// the clip equals the entire device surface. The canonical
    /// post-`begin_frame_into` clip is therefore "the full surface
    /// in logical coordinates" — frame N+1's clip MUST match frame N's
    /// for the temporal-seam invariant to hold.
    ///
    /// Foreign-type discipline (anti-pattern #2 carrier): we surface
    /// the clip as a 4-element `f32` array, NOT a `skia_safe::Rect`,
    /// so the __test-support entry point doesn't leak Skia types into
    /// downstream test crates.
    ///
    /// [lc]: https://api.skia.org/classSkCanvas.html#a4d0c6ec97aa6027bf8b88a16d44c0e0d
    #[cfg(any(test, feature = "__test-support"))]
    pub fn __p1_10_1_clip_bounds_for_test(&mut self) -> Option<[f32; 4]> {
        let surface = self.raster.as_mut()?;
        let r = surface.canvas().local_clip_bounds()?;
        Some([r.left, r.top, r.right, r.bottom])
    }

    /// Test support: read a behavioral snapshot of
    /// per-frame paint state by drawing a known fixture and reading
    /// back a representative pixel. Skia's `Canvas` does NOT have a
    /// persistent "current paint" — every draw call constructs a
    /// fresh `SkPaint` via `paint_convert::build_fill_paint` /
    /// `build_stroke_paint`. The seam-leak shape would be a future
    /// refactor that promotes `SkPaint` onto `WindowPainterState` /
    /// `SkiaPainter` and forgot to reset it per frame; the witness
    /// is "drawing the same `Paint` against an entry-state canvas
    /// produces the same pixel output every frame."
    ///
    /// This method renders a 4x4 red square at (0,0) in pre-multiplied
    /// non-AA fill mode and reads the centroid pixel back as RGBA8.
    /// Cross-frame the value MUST be byte-equal — any drift signals
    /// a per-frame paint-state leak.
    ///
    /// Returns `[r, g, b, a]` of pixel (1,1) in the rendered fixture,
    /// or `None` if surface readback fails (zero-size, alloc failure).
    /// The fixture is drawn AT (0,0) in logical pixels, so it
    /// inherits the per-frame `scale()` if applicable; that's
    /// load-bearing because the test must distinguish "matrix leak"
    /// (covered by the matrix test) from "paint-state leak" (covered here).
    ///
    /// Documented degradation: Skia's canvas
    /// does not expose a current-paint accessor (SkPaint is per-call,
    /// not canvas-resident). A behavioral observation — the same
    /// `Paint::Solid(Color::rgb(255, 0, 0))` produces the same pixel
    /// every frame — is the strongest cross-frame paint-state
    /// invariant the raster backend admits.
    ///
    /// Foreign-type discipline: `[u8; 4]` return surface, no
    /// `skia_safe::*` leak.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn __p1_10_1_paint_state_snapshot_for_test(&mut self) -> Option<[u8; 4]> {
        use skia_safe::Rect as SkRect;
        let surface = self.raster.as_mut()?;
        let width_i32 = surface.width();
        let height_i32 = surface.height();
        if width_i32 < 4 || height_i32 < 4 {
            return None;
        }
        // Save / fixture-draw / restore so we don't bleed fixture
        // pixels into the caller's continued-frame state. The save
        // count snapshot is taken AFTER `begin_frame_into`'s
        // `entry_save_count` capture, so pairing save+restore here
        // leaves canvas state observably identical for downstream
        // operations.
        let canvas = surface.canvas();
        canvas.save();
        let mut sk_paint = skia_safe::Paint::new(skia_safe::Color4f::new(1.0, 0.0, 0.0, 1.0), None);
        sk_paint.set_anti_alias(false);
        canvas.draw_rect(SkRect::from_xywh(0.0, 0.0, 4.0, 4.0), &sk_paint);
        canvas.restore();
        // Read pixel (1,1) — interior of the fixture, away from edges
        // where any sub-pixel coverage variance would bite.
        let info = skia_safe::ImageInfo::new(
            (1, 1),
            skia_safe::ColorType::RGBA8888,
            skia_safe::AlphaType::Premul,
            None,
        );
        let mut rgba = [0u8; 4];
        let read_ok = surface.read_pixels(&info, &mut rgba, 4, (1, 1));
        if !read_ok {
            return None;
        }
        Some(rgba)
    }

    /// Test support: read the persistent swizzle
    /// scratch buffer's current capacity (`Vec::capacity` not
    /// `Vec::len`). Used by the cross-frame allocation-rate test to
    /// witness the canonical-hot-path allocation invariant: under
    /// same-size frames, the swizzle buffer's underlying allocation
    /// MUST stay constant frame-over-frame.
    ///
    /// Pairs with the existing
    /// [`WindowPainterState::swizzle_buf_capacity_for_test`]
    /// — that surface samples the persistent state
    /// pre-`begin_frame_into`; this surface samples the per-frame
    /// painter mid-frame so the test can assert capacity stability
    /// at every frame boundary, not just the cross-frame return path.
    ///
    /// Documented allocation-tracking scope: this hook instruments the
    /// canonical hot paths (swizzle buffer, paint cache, raster
    /// surface) via existing accessors, NOT the full allocation graph
    /// (there is no `#[global_allocator]` hook); the documented hot
    /// paths are witnessed behaviorally. Anti-pattern #11 surface — the __test-support hook
    /// satisfies the production-caller-required clause via the
    /// production code that holds `swizzle_buf` itself
    /// (`SkiaPainter::end_frame`'s `blit::surface_to_u32_slice`
    /// call site is the production hot path).
    ///
    /// Foreign-type discipline: `usize` return, no `skia_safe::*`
    /// leak.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn __p1_10_1_swizzle_buf_capacity_for_test(&self) -> usize {
        self.swizzle_buf.capacity()
    }

    /// **Test-support forwarder.** Thin, NON-reimplementing forwarder to
    /// the production `Self::present_source_for_buffer` decision site (the
    /// single path `end_frame` routes the present source through). Lets the
    /// downstream `seam_*` witness crate drive the REAL E7 size-mismatch
    /// black-frame recovery — NOT a local copy of the math — so a mutation of
    /// the production fn (drop the swizzle, wrong length, age-0 tail) is killed.
    /// One expression; the witness's band-aid immunity comes from asserting REAL
    /// presented-pixel observables (length + zero `0x00000000`) over this output.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn __p7h_02_present_source_for_buffer_for_test(
        swizzled: &[u32],
        buffer_len: usize,
    ) -> Vec<u32> {
        Self::present_source_for_buffer(swizzled, buffer_len)
    }

    /// **Companion to `Self::begin_frame_into`.**
    /// Consume the per-frame painter and reconstitute the persistent
    /// state (raster surface, cache LRU, swizzle buffer) for next
    /// frame. Lifetime cumulative counters get the per-frame deltas
    /// added.
    ///
    /// The painter's `present` closure has already been consumed by
    /// [`Self::end_frame`] (the canonical pre-call) — this method
    /// performs the bookkeeping post-present. Calling
    /// `end_frame_back_into` without first calling `end_frame` is a
    /// programming error: the present closure leaks (the buffer is
    /// never presented to the screen). Debug-asserts on this in
    /// debug builds.
    pub fn end_frame_back_into(
        mut self,
        prev_lifetime_glyphs: u64,
        prev_lifetime_fills: u64,
    ) -> WindowPainterState {
        self.finish_frame_state();
        debug_assert!(
            self.present.is_none() || self.is_test_mode,
            "end_frame_back_into called before end_frame: the present \
             closure was not consumed; the buffer will leak"
        );
        WindowPainterState {
            raster: self.raster,
            cache: self.cache,
            swizzle_buf: self.swizzle_buf,
            glyph_count_lifetime: prev_lifetime_glyphs.saturating_add(self.glyph_count as u64),
            fill_pixel_count_lifetime: prev_lifetime_fills.saturating_add(self.fill_pixel_count),
            image_cache: self.image_cache,
            gradient_cache: self.gradient_cache,
            effect_cache: self.effect_cache,
            shadow_cache: self.shadow_cache,
            rounded_coverage: self.rounded_coverage,
            // Production softbuffer path — the full-clear observability
            // field is Card-B-only (the persistent test path
            // `begin_test_frame_into` / `end_test_frame_into` writes it);
            // this production reclaim leaves it at the inert default.
            took_full_clear_last_frame: false,
            composite: kept_composite(self.composite, self.overlay_phase),
            #[cfg(any(test, feature = "__test-support"))]
            last_frame_composited: self.overlay_phase,
        }
    }

    /// Drain the test-mode surface back. Returns `None` if the painter
    /// was constructed via [`Self::begin_frame`].
    ///
    /// Visibility: `pub(crate)` under
    /// `cfg(any(test, feature = "__test-support"))` per Q18. Pairs with
    /// [`Self::for_test`]: callers wrap a surface, drive `Painter` trait
    /// methods, then reclaim the surface here so the golden harness can
    /// read pixels back.
    #[cfg(any(test, feature = "__test-support"))]
    /// Pixels written from held fills, and pixels held, so far.
    #[cfg(test)]
    pub(super) fn held_tally_for_test(&self) -> (i64, i64) {
        self.raster.held_tally()
    }

    /// Pixels kept held under a translucent fill so far.
    #[cfg(test)]
    pub(super) fn held_tinted_for_test(&self) -> i64 {
        self.raster.held_tinted()
    }

    /// Start the held-fill tally again from nothing.
    #[cfg(test)]
    pub(super) fn reset_held_tally_for_test(&self) {
        self.raster.reset_held_tally();
    }

    #[cfg(any(test, feature = "__test-support"))]
    pub(crate) fn into_test_surface(mut self) -> Option<skia_safe::Surface> {
        SkiaTarget::settle_fills(&mut self);
        if !self.is_test_mode {
            return None;
        }
        self.raster.into_inner()
    }
}

/// **Outcome-trace helper.** Compute the conservative pixel
/// area of a rectangle (`width.ceil() * height.ceil()`) for the
/// painter's `fill_pixel_count` accumulator. Saturates at `u64::MAX`
/// to make sign-up arithmetic safe across pathological widget bounds.
fn rect_area_pixels(rect: Rect) -> u64 {
    let w = rect.size.width.abs().ceil() as u64;
    let h = rect.size.height.abs().ceil() as u64;
    w.saturating_mul(h)
}

// ─── Shared Skia draw-core (Phase 7 / p7-02a — SHARED-DRAW-CORE amendment) ───
//
// The `SkiaTarget` backend-glue trait + the ONE blanket
// `impl<T: SkiaTarget> Painter for T` are the SINGLE SOURCE OF TRUTH for every
// Skia-backed drawing-method body (the careful `concat` Affine→Matrix mapping,
// `rotate` radians→degrees, paint/clip setup, draw_text/image/rrect, the
// outcome-trace counter accumulation, the P3.9 deferred-clear/multi-clip
// machinery). `SkiaPainter` (CPU raster, below) and the compositor's recorder (GPU,
// `compositor/recording.rs`) each implement ONLY the small `SkiaTarget` glue (their
// canvas + caches + counters + the deferred-clear arm) and get the WHOLE
// `Painter` surface for free via the blanket.
//
// SCOPE of this refactor (the D4 HONEST TRADE): ONLY the drawing-method
// DISPATCH moves behind the glue — the bodies are byte-for-byte the same Skia
// calls they were as `impl Painter for SkiaPainter`, so the CPU output is
// unchanged (the AP#18 goldens-unchanged regression gate). The softbuffer
// `begin_frame_into<D, W>` / type-erased `PresentFn` / blit / `end_frame`
// present machinery / the `__sa48_*` seams are NOT on the trait and are NOT
// touched.

/// Disjoint view of the painter parts a drawing-method body needs TOGETHER in
/// one borrow.
///
/// `fill_rect` (and the other `fill_*` ops) must hold `&mut gradient_cache` to
/// build the paint AND the canvas to draw AND `&mut fill_pixel_count` to
/// accumulate the outcome-trace — three disjoint fields that cannot be reached
/// through three separate `&mut self` accessor calls. The implementor borrows
/// its own disjoint fields once and hands them back bundled here, so the shared
/// blanket bodies route through `SkiaTarget` without aliasing.
#[derive(Clone, Copy)]
enum LayerReplay {
    Empty,
    Solid {
        rect: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        radius: Option<f32>,
        color: crate::Color,
    },
    Unavailable,
}
/// Wipe a finished raster layer (only where it has ink) and keep its surface
/// for the next layer. `ink` is the scan of the layer's confined region
/// (`None`: not scannable, the surface is dropped).
fn recycle_layer(
    scratch: &mut super::layer_scratch::LayerScratch,
    mut layer: NativeLayer,
    ink: Option<Option<skia_safe::IRect>>,
) {
    let Some(ink) = ink else {
        return;
    };
    if layer.culled {
        return;
    }
    let canvas = layer.surface.canvas();
    canvas.restore_to_count(1);
    if let Some(ink) = ink {
        canvas.save();
        canvas.clip_rect(SkRect::from(ink), None, Some(false));
        canvas.clear(skia_safe::Color::TRANSPARENT);
        canvas.restore();
    }
    scratch.give(layer.surface);
}
pub(crate) struct NativeLayer {
    pub(crate) surface: skia_safe::Surface,
    opacity: f32,
    parent_depth: usize,
    replay: LayerReplay,
    /// Raster backing only: the device rectangle drawing was confined to at
    /// push (everything outside it is still transparent), when the surface
    /// can be scanned for ink and returned to the scratch pool.
    scratch: Option<skia_safe::IRect>,
    /// Pushed under an empty clip: a one-pixel backing that holds no ink.
    culled: bool,
    /// Where the backing's first pixel sits on the surface under it.
    origin: (i32, i32),
}
impl NativeLayer {
    // Any other drawing/state access disqualifies the single-primitive route.
    // This is deliberately conservative, including read-only canvas queries.
    pub(crate) fn accessed(&mut self) {
        self.replay = LayerReplay::Unavailable;
    }
}

pub(crate) struct DrawParts<'a> {
    /// The Skia canvas to draw into this frame (`None` on the zero-size
    /// no-surface path; the GPU painter's canvas is always `Some`).
    pub(crate) canvas: Option<&'a skia_safe::Canvas>,
    /// The per-painter gradient-shader cache the `fill_*` ops consult.
    pub(crate) gradient_cache: &'a mut GradientCache,
    pub(crate) rounded_coverage: &'a mut super::rounded_coverage::RoundedCoverage,
    /// The per-painter runtime-effect shader cache the `fill_rect_effect` op
    /// consults (C1). Disjoint from `gradient_cache` + `canvas` so the effect
    /// body borrows all three at once without aliasing.
    pub(crate) effect_cache: &'a mut EffectCache,
    /// The cumulative glyph counter `draw_paragraph` accumulates.
    pub(crate) glyph_count: &'a mut u32,
    /// The cumulative fill-pixel counter the `fill_*` / `draw_paragraph` ops
    /// accumulate.
    pub(crate) fill_pixel_count: &'a mut u64,
}

/// Backend glue — the ONLY thing each Skia-backed painter implements BY HAND.
///
/// Everything a `Painter` drawing-method body needs comes through these
/// accessors; the bodies themselves live ONCE in the blanket
/// `impl<T: SkiaTarget> Painter for T` below. `SkiaPainter` (raster) and
/// the compositor's recorder (GPU) each impl this trait (a handful of trivial field
/// accessors) and get the full `Painter` impl for free.
///
/// `pub(crate)` — an internal mechanism, never a public signature (the public
/// conformance target stays `Painter`, reached via the blanket).
pub(crate) trait SkiaTarget {
    fn record_material(
        &mut self,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        _radius: f32,
        _material: crate::BackdropMaterial,
        _group_opacity: Option<f32>,
    ) -> bool {
        false
    }

    #[cfg(all(
        feature = "__wgpu-core",
        any(target_os = "macos", windows, target_os = "linux")
    ))]
    fn record_state(&mut self, _op: crate::__private::compositor::StateOp) {}
    #[cfg(all(
        feature = "__wgpu-core",
        any(target_os = "macos", windows, target_os = "linux")
    ))]
    #[cfg(feature = "__runtime-internal")]
    fn record_viewport(
        &mut self,
        _viewport: &crate::__private::compositor::Viewport,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) -> bool {
        false
    }

    fn is_vector(&self) -> bool {
        false
    }
    /// Whether what this target draws lands on the device pixel grid of its
    /// current matrix: a raster surface, and the compositor's recording, which
    /// is rasterized at that matrix. Paragraph origins snap to the grid and hard
    /// clips round half-pixel edges outward only there. A vector page has no
    /// grid.
    fn on_pixel_grid(&self) -> bool {
        !self.is_vector()
    }
    /// Whether this target's recording is replayed by a GPU context (the
    /// compositor's scene recorder): rect / rounded-rect shadows are then
    /// recorded analytically, as on a GPU canvas, instead of rasterized on
    /// the CPU at record time.
    fn replays_on_gpu(&self) -> bool {
        false
    }
    fn vector_restored(&mut self) {}
    fn vector_clip(&mut self, _rect: SkRect) {}
    fn vector_link(&mut self, _rect: SkRect, _url: &str) {}
    fn vector_destination_link(&mut self, _rect: SkRect, _destination: crate::PdfDestination) {}
    fn vector_destination(
        &mut self,
        _point: skia_safe::Point,
        _destination: crate::PdfDestination,
    ) {
    }
    fn reject_vector_operation(&mut self, _operation: &'static str) -> bool {
        false
    }
    fn push_vector_layer(&mut self, _opacity: f32) -> bool {
        false
    }
    fn pop_vector_layer(&mut self) -> bool {
        false
    }
    /// Hold a nine-slice shadow blit back until the next op on its surface
    /// (see [`super::surface::RasterSurface::defer_shadow`]). Returns the
    /// shadow when this target does not hold blits back; the caller then
    /// draws it at once.
    fn defer_shadow(
        &mut self,
        shadow: super::surface::DeferredShadow,
    ) -> Option<super::surface::DeferredShadow> {
        Some(shadow)
    }
    /// Take the held-back shadow of the surface [`Self::canvas`] draws to,
    /// if any; the caller draws it on that canvas before anything else.
    fn take_deferred_shadow(&mut self) -> Option<super::surface::DeferredShadow> {
        None
    }
    fn layers(&mut self) -> &mut Vec<NativeLayer>;

    #[cfg(test)]
    fn rounded_coverage_for_test(&self) -> &super::rounded_coverage::RoundedCoverage;

    /// The Skia canvas to draw into this frame (the transform/clip-only ops
    /// `save`/`translate`/`clip_rect`/… reach the canvas through this; `None`
    /// on the no-surface path).
    fn canvas(&mut self) -> Option<&skia_safe::Canvas>;

    /// The canvas + gradient cache + outcome-trace counters, as disjoint
    /// borrows, for the `fill_*` / `draw_paragraph` ops that need them
    /// together (see [`DrawParts`]).
    fn draw_parts(&mut self) -> DrawParts<'_>;

    /// The per-painter decoded-image LRU consumed by `draw_image_cached`.
    fn image_cache(&mut self) -> &mut ImageCache;

    /// The per-painter rasterized-drop-shadow cache consumed by
    /// `draw_shadow` (GAPS G73).
    fn shadow_cache(&mut self) -> &mut ShadowCache;

    /// The per-painter laid-out-paragraph LRU consumed by
    /// `draw_paragraph_cached`.
    fn paint_cache(&mut self) -> &mut PaintCache;

    /// Cumulative glyph count since this painter was constructed (the
    /// outcome-trace accessor `glyph_count_since_frame_start` reads it).
    fn glyph_count(&self) -> u32;

    /// Cumulative fill-pixel count since this painter was constructed (the
    /// outcome-trace accessor `fill_pixel_count_since_frame_start` reads it).
    fn fill_pixel_count(&self) -> u64;

    /// The save-count snapshot at frame start — the deferred-clear
    /// backdrop path drops to this depth to escape the damage clip.
    fn entry_save_count(&self) -> usize;

    /// Non-consuming peek of the one-shot fresh-surface full-clear arm (the
    /// on-screen-black fix). The GPU painter mirrors the
    /// raster contract: it reports its persistent OFFSCREEN's one-shot arm (a
    /// fresh/realloc'd offscreen is undefined GPU content, so its first frame
    /// full-clears once; `begin_frame` consumes the arm in production).
    fn needs_full_clear(&self) -> bool;

    /// Consume the one-shot fresh-surface full-clear arm. Returns its
    /// prior value and clears it.
    fn take_needs_full_clear(&mut self) -> bool;

    /// `true` ⟺ this Skia target retains the previous frame's pixels OUTSIDE
    /// the damage region — the partial-repaint precondition (RC1). The CPU
    /// raster backend (`SkiaPainter`, a persistent `RasterSurface`) returns
    /// `true`; the compositor's GPU targets answer for their own retained
    /// textures. The blanket
    /// `Painter::target_retains_content` delegates here, and `Runtime::paint`
    /// ANDs the result into its partial-repaint gate so a non-retaining target
    /// full-walks. Kept alongside `needs_full_clear` (both are answered from
    /// the same persistent backing on each target) so the two stay consistent.
    fn target_retains_content(&self) -> bool;

    /// **Bug-A (paint-damage erasure) — damage-clip re-apply hook.** Store the
    /// EXACT `SkPath` that the most recent `clip_to_damage_rects` installed, so
    /// the fresh-surface backdrop branch of `clear_active_clip` can re-apply it
    /// after escaping the clip (rather than dropping it and painting the widget
    /// walk unclipped). Default no-op: only the raster `SkiaPainter` — the sole
    /// target whose `clear_active_clip` takes the fresh-surface escape — records
    /// it; the GPU glue never escapes a clip and can ignore the path.
    fn set_damage_clip_path(&mut self, _path: skia_safe::Path) {}

    /// **Bug-A** — consume the stored damage-clip path (see
    /// [`Self::set_damage_clip_path`]). Consume-once per frame: cleared here so
    /// a later `clear_active_clip` with no fresh clip re-applies nothing.
    /// Default `None`.
    fn take_damage_clip_path(&mut self) -> Option<skia_safe::Path> {
        None
    }

    /// Record the device rectangles of the damage clip just installed at
    /// canvas save count `depth`. Default no-op, like the path above.
    fn set_damage_pieces(&mut self, _pieces: Vec<skia_safe::IRect>, _depth: usize) {}

    /// The device rectangles of the damage clip while it is installed,
    /// otherwise empty.
    fn damage_pieces(&self) -> &[skia_safe::IRect] {
        &[]
    }

    /// The canvas was restored to save count `depth`: a damage clip
    /// installed deeper than that is gone.
    fn damage_restored(&mut self, _depth: usize) {}

    /// Private persistence-store retarget. Retained window targets copy the tree
    /// into a fresh overlay destination; graph and bare raster targets do not.
    fn prepare_overlay_target(&mut self) -> bool {
        false
    }

    /// Private diagnostic query for legacy retained-target tests.
    fn is_overlay_target(&self) -> bool {
        false
    }

    /// This frame's ink log, when the target keeps one.
    fn ink_watch(&mut self) -> Option<&mut super::ink_watch::InkWatch> {
        None
    }

    /// Start the ink log. Only a retained window store keeps one.
    fn ink_begin(&mut self) -> bool {
        false
    }

    /// Whether drawing currently lands straight in the window store.
    fn ink_direct(&mut self) -> bool {
        false
    }

    /// Move retained store pixels; see `sealed::Painter::shift_pixels`.
    fn shift_store(&mut self, _rect: crate::ink::DeviceRect, _dx: i32, _dy: i32) -> bool {
        false
    }

    /// Whether an opaque fill drawn now could be held back (see
    /// `deferred_fill`). Only a retained window store that logs its ink can.
    fn may_hold_fills(&mut self) -> bool {
        false
    }

    /// Hold back an opaque fill of exactly the device pixels `area` instead
    /// of drawing it. `false` when it was not held and must be drawn.
    fn hold_fill(&mut self, _area: skia_safe::IRect, _ink: super::deferred_fill::Ink) -> bool {
        false
    }

    /// A direct operation is about to draw: write the held-back pixels it
    /// may touch and forget the ones it replaces.
    fn fills_reached(&mut self, _reach: super::ink_watch::Reach) {}

    /// Write every held-back pixel. Called before anything reads or draws on
    /// the target other than through an operation that logs its ink.
    fn settle_fills(&mut self) {}

    /// See [`RasterSurface::shadow_over_flats`]. Empty when the shadow is
    /// blitted the ordinary way.
    fn shadow_over_flats(
        &mut self,
        _shadow: &super::surface::DeferredShadow,
        _hole: Option<skia_safe::IRect>,
    ) -> Vec<super::surface::ShadowOverFlat> {
        Vec::new()
    }

    /// The colours flat held-back fills still owe under `area`, when
    /// together they owe every pixel of it.
    fn held_flats(&mut self, _area: skia_safe::IRect) -> Option<Vec<[u8; 4]>> {
        None
    }

    /// Keep the pixels of `area` held back, each in the colour `to` pairs
    /// with the one it was held in.
    fn recolor_held(&mut self, _area: skia_safe::IRect, _to: &[([u8; 4], [u8; 4])]) {}
}

/// What became of a translucent fill laid over held-back fills.
enum Tint {
    /// Nothing: it must be drawn now, all of it.
    No,
    /// Every pixel of it stays held back; nothing is left to draw.
    Whole,
    /// These pixels of it stay held back; the rest must be drawn now.
    Inner(skia_safe::IRect),
}

/// Lay a translucent fill of `rect` with `color` and corner `radius` over
/// fills that are still held back: the pixels it covers in full stay held,
/// in the colour the fill leaves on them.
fn tint_held<T: SkiaTarget>(
    target: &mut T,
    rect: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    radius: f32,
    color: crate::Color,
) -> Tint {
    use super::gradient_fill::{self, Area};
    if !target.may_hold_fills() {
        return Tint::No;
    }
    let parts = target.draw_parts();
    let Some(canvas) = parts.canvas else {
        return Tint::No;
    };
    if parts.rounded_coverage.has_active_clip(canvas) {
        return Tint::No;
    }
    let sk_rect = SkRect::from_xywh(
        rect.origin.x,
        rect.origin.y,
        rect.size.width,
        rect.size.height,
    );
    let whole = match gradient_fill::area(canvas, sk_rect) {
        Area::Pixels(area) if radius <= 0.0 => Some(area),
        _ => None,
    };
    let Some(area) = whole.or_else(|| gradient_fill::inner_area(canvas, sk_rect, radius)) else {
        return Tint::No;
    };
    if i64::from(area.width()) * i64::from(area.height()) < super::deferred_fill::WORTHWHILE {
        return Tint::No;
    }
    let info = canvas.image_info();
    let sk_paint = paint_convert::normalized_fill_paint(
        &Paint::Solid(color),
        parts.gradient_cache,
        Some(rect),
        &skia_safe::Matrix::new_identity(),
        parts.effect_cache,
    );
    let Some(under) = target.held_flats(area) else {
        return Tint::No;
    };
    let colour = [color.r(), color.g(), color.b(), color.a()];
    let mut to = Vec::with_capacity(under.len());
    for from in under {
        let Some(left) = super::deferred_fill::blend(&info, from, colour, &sk_paint) else {
            return Tint::No;
        };
        to.push((from, left));
    }
    target.recolor_held(area, &to);
    if whole.is_some() {
        Tint::Whole
    } else {
        Tint::Inner(area)
    }
}

/// Run `draw` on `canvas` with the device pixels `inner` clipped out.
fn draw_around(canvas: &skia_safe::Canvas, inner: skia_safe::IRect, draw: impl FnOnce()) {
    let matrix = canvas.local_to_device();
    canvas.save();
    canvas.reset_matrix();
    canvas.clip_irect(inner, skia_safe::ClipOp::Difference);
    canvas.set_matrix(&matrix);
    draw();
    canvas.restore();
}

/// The reach of a logged fill that leaves the pixels `inner` alone.
fn around(logged: LoggedInk, inner: skia_safe::IRect) -> LoggedInk {
    let hole = crate::ink::DeviceRect::new(inner.left, inner.top, inner.right, inner.bottom);
    (
        logged.0,
        logged.1.map(|(outer, _, cover)| (outer, Some(hole), cover)),
    )
}

/// Hold back an opaque fill of `rect` with `color` and corner `radius` (see
/// `deferred_fill`) where it covers whole pixels: all of a square fill on
/// the pixel grid, otherwise its inside, leaving the edge to be drawn now.
fn hold_solid<T: SkiaTarget>(
    target: &mut T,
    rect: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    radius: f32,
    color: crate::Color,
) -> Tint {
    use super::gradient_fill::{self, Area};
    if !target.may_hold_fills() {
        return Tint::No;
    }
    let parts = target.draw_parts();
    let planned = parts.canvas.and_then(|canvas| {
        if parts.rounded_coverage.has_active_clip(canvas) {
            return None;
        }
        let sk_rect = SkRect::from_xywh(
            rect.origin.x,
            rect.origin.y,
            rect.size.width,
            rect.size.height,
        );
        let whole = match gradient_fill::area(canvas, sk_rect) {
            Area::Pixels(area) if radius <= 0.0 => Some(area),
            _ => None,
        };
        let area = whole.or_else(|| gradient_fill::inner_area(canvas, sk_rect, radius))?;
        Some((area, whole.is_some(), gradient_fill::pixel(canvas, color)))
    });
    match planned {
        Some((area, whole, pixel))
            if target.hold_fill(area, super::deferred_fill::Ink::Flat(pixel)) =>
        {
            if whole {
                Tint::Whole
            } else {
                Tint::Inner(area)
            }
        }
        _ => Tint::No,
    }
}

/// Log a replayed text recording that draws inside `measured`, in the
/// coordinates it is replayed in.
pub(crate) fn note_text_ink<T: SkiaTarget>(target: &mut T, measured: SkRect) {
    note_ink(
        target,
        super::ink_watch::InkShape::Within(openapp_geo::space::Rect::new(
            measured.left,
            measured.top,
            measured.width(),
            measured.height(),
        )),
    );
}

/// Log one drawing operation of `target` in its ink log, if it keeps one,
/// and have the held-back fills it reaches written before it draws.
fn note_ink<T: SkiaTarget>(target: &mut T, shape: super::ink_watch::InkShape) {
    let logged = log_ink(target, shape);
    reach_fills(target, logged);
}

/// What [`log_ink`] found: whether the operation draws straight into the
/// store, and what it reaches there.
type LoggedInk = (bool, Option<super::ink_watch::Reach>);

/// Log one drawing operation without acting on held-back fills. The caller
/// passes the result to [`reach_fills`] before it draws.
fn log_ink<T: SkiaTarget>(target: &mut T, shape: super::ink_watch::InkShape) -> LoggedInk {
    let direct = target.ink_direct();
    let reach = target.ink_watch().and_then(|watch| watch.op(shape, direct));
    (direct, reach)
}

/// Have the held-back fills an operation reaches written.
fn reach_fills<T: SkiaTarget>(target: &mut T, (direct, reach): LoggedInk) {
    match reach {
        Some(reach) if direct => target.fills_reached(reach),
        // A clip that leaves the operation nothing to touch.
        None if direct && target.ink_watch().is_some() => {}
        // It lands elsewhere (a layer, the composite, a page) and reaches the
        // store only when that is composited, which settles for itself.
        _ if !direct => {}
        // No log to say what it reaches.
        _ => target.settle_fills(),
    }
}

/// GAPS G73 — build the drop-shadow image filter (blur + `spread`
/// morphology) shared by BOTH the direct draw and the cached-raster build,
/// so the two produce a byte-identical filter graph.
///
/// `Shadow::spread` inflates (>0) / contracts (<0) the casting footprint
/// *before* the blur, composed as the drop-shadow's INPUT morphology filter
/// (`dilate` / `erode`). Finiteness-SSOT: a non-finite spread degrades to 0
/// (no-op); `spread == 0.0` passes `None` (the pre-spread fast path). Skia
/// returns `None` for a degenerate filter graph — forwarded, never
/// `.expect()`-panicked.
#[cfg(feature = "skia")]
fn build_shadow_filter(shadow: &Shadow) -> Option<skia_safe::ImageFilter> {
    let spread = if shadow.spread.is_finite() {
        shadow.spread
    } else {
        0.0
    };
    let input = if spread > 0.0 {
        skia_safe::image_filters::dilate((spread, spread), None, None)
    } else if spread < 0.0 {
        skia_safe::image_filters::erode((-spread, -spread), None, None)
    } else {
        None
    };
    skia_safe::image_filters::drop_shadow(
        (shadow.offset.x, shadow.offset.y),
        (shadow.blur.max(0.0), shadow.blur.max(0.0)),
        skia_safe::Color::from_argb(
            shadow.color.a(),
            shadow.color.r(),
            shadow.color.g(),
            shadow.color.b(),
        ),
        None,
        input,
        None,
    )
}

/// GAPS G73 — the shadow paint (anti-aliased, `shadow.color` fill, the given
/// image filter). Shared by the direct draw and the cached-raster build so
/// both rasterize identically.
#[cfg(feature = "skia")]
fn shadow_paint(shadow: &Shadow, filter: Option<skia_safe::ImageFilter>) -> skia_safe::Paint {
    let mut sk_paint = skia_safe::Paint::default();
    sk_paint.set_anti_alias(true);
    let color = paint_convert::to_color4f(shadow.color);
    sk_paint.set_color4f(color, None);
    sk_paint.set_image_filter(filter);
    sk_paint
}

/// GAPS G73 — the ORIGINAL uncached draw: draw the path through the
/// drop-shadow filter directly onto `canvas`. The cache falls back to this
/// for a non-axis-aligned transform or a declined rasterization; it is also
/// the reference the pixel-identity witness compares the cached blit against.
#[cfg(feature = "skia")]
pub(super) fn draw_shadow_direct(
    canvas: &skia_safe::Canvas,
    skia_path: &skia_safe::Path,
    shadow: &Shadow,
) {
    let filter = build_shadow_filter(shadow);
    let paint = shadow_paint(shadow, filter);
    canvas.draw_path(skia_path, &paint);
}

/// GAPS G73 — rasterize the shadow ONCE into an offscreen device-resolution
/// image, returning it plus the geometry needed to blit it back.
///
/// The offscreen is sized to Skia's OWN computed filter output bounds
/// ([`skia_safe::ImageFilter::filter_bounds`]) for the normalized path (box
/// top-left at the origin) at the device `scale`, so the raster captures
/// every pixel the direct blur would produce — the basis for byte-identity.
/// The normalized path is rendered under the composed transform
/// `translate(-out_origin) · scale(scale) · translate(-bounds_origin)`, so
/// the filter output's device top-left lands at the raster's `(0,0)`.
///
/// Returns `None` (caller falls back to a direct draw) for a degenerate
/// scale / path, a non-buildable filter, or a pathologically large footprint
/// (a guard against an absurd blur exhausting memory).
#[cfg(feature = "skia")]
fn build_shadow_raster(
    skia_path: &skia_safe::Path,
    shadow: &Shadow,
    scale: f32,
    phase: (f32, f32),
) -> Option<ShadowRaster> {
    if !scale.is_finite() || scale <= 0.0 {
        return None;
    }
    let filter = build_shadow_filter(shadow)?;
    let bounds = *skia_path.bounds();
    let (w, h) = (bounds.width(), bounds.height());
    if !w.is_finite() || !h.is_finite() || w <= 0.0 || h <= 0.0 {
        return None;
    }
    // Normalized-path device source rect (box top-left at the sub-pixel
    // `phase` from the origin).
    let src_w = (w * scale + phase.0).ceil() as i32;
    let src_h = (h * scale + phase.1).ceil() as i32;
    if src_w <= 0 || src_h <= 0 {
        return None;
    }
    let src = skia_safe::IRect::from_xywh(0, 0, src_w, src_h);
    let ctm = skia_safe::Matrix::scale((scale, scale));
    let out = filter.filter_bounds(
        src,
        &ctm,
        skia_safe::image_filter::MapDirection::Forward,
        None,
    );
    let (iw, ih) = (out.width(), out.height());
    if iw <= 0 || ih <= 0 {
        return None;
    }
    // Footprint guard: bail to the direct draw beyond 64M device px (~256 MB
    // at RGBA8) so an absurd blur/spread can never exhaust memory via the
    // cache.
    if (iw as i64) * (ih as i64) > 64 * 1024 * 1024 {
        return None;
    }
    let info = skia_safe::ImageInfo::new_n32_premul((iw, ih), None);
    let mut surface = skia_safe::surfaces::raster(&info, None, None)?;
    {
        let canvas = surface.canvas();
        canvas.clear(skia_safe::Color::TRANSPARENT);
        // offscreen = scale·(p − bounds_origin) + phase − out_origin, composed
        // outermost-first: translate(phase − out_origin) · scale ·
        // translate(−bounds).
        canvas.translate((phase.0 - out.left as f32, phase.1 - out.top as f32));
        canvas.scale((scale, scale));
        canvas.translate((-bounds.left, -bounds.top));
        let paint = shadow_paint(shadow, Some(filter));
        canvas.draw_path(skia_path, &paint);
    }
    let image = surface.image_snapshot();
    Some(ShadowRaster {
        image,
        off_x: out.left as f32 / scale,
        off_y: out.top as f32 / scale,
        width: iw as f32 / scale,
        height: ih as f32 / scale,
        origin_px: (out.left, out.top),
        stretch: (None, None),
        tiles: Default::default(),
    })
}

/// GAPS G73 — cut a full shadow raster down to its nine-slice template:
/// `slice` is the stretch column / row's distance in device px from the box's
/// left / top edge, `extra` how many device px the template is shorter than
/// the box the raster was built for. The template keeps the raster's columns
/// up to and including the stretch column and its last columns from `extra`
/// past it (rows likewise), copied 1:1 — so a blit that re-inserts `extra`
/// copies of the stretch column / row gives back the full raster exactly.
///
/// The template is CUT from a full build rather than rendered from a shorter
/// box: Skia's anti-aliasing of a rounded rect's right-hand corners depends on
/// the box's width (same right edge, different left edge → a few corner
/// pixels differ by a few levels), so only the box's own render reproduces
/// them. The full raster is transient (dropped on return); the cache keeps the
/// template only. An axis without a stretch position is kept whole.
fn cut_shadow_template(
    full: ShadowRaster,
    slice: (Option<i32>, Option<i32>),
    extra: (i32, i32),
) -> Option<ShadowRaster> {
    let (iw, ih) = (full.image.width(), full.image.height());
    let column = slice.0.and_then(|k| k.checked_sub(full.origin_px.0));
    let row = slice.1.and_then(|k| k.checked_sub(full.origin_px.1));
    let cut_x = if column.is_some() { extra.0.max(0) } else { 0 };
    let cut_y = if row.is_some() { extra.1.max(0) } else { 0 };
    let (tw, th) = (iw.checked_sub(cut_x)?, ih.checked_sub(cut_y)?);
    if tw <= 0
        || th <= 0
        || column.is_some_and(|c| c < 0 || c + 1 >= tw)
        || row.is_some_and(|r| r < 0 || r + 1 >= th)
    {
        return None;
    }
    let stretch = (column, row);
    if (cut_x, cut_y) == (0, 0) {
        return with_stretch_tiles(ShadowRaster { stretch, ..full });
    }
    // (template from, template to, raster offset) per axis.
    let spans = |len: i32, at: Option<i32>, cut: i32| -> Vec<(i32, i32, i32)> {
        match at {
            Some(c) if cut > 0 => vec![(0, c + 1, 0), (c + 1, len, cut)],
            _ => vec![(0, len, 0)],
        }
    };
    let info = skia_safe::ImageInfo::new_n32_premul((tw, th), None);
    let mut surface = skia_safe::surfaces::raster(&info, None, None)?;
    {
        let canvas = surface.canvas();
        let mut paint = skia_safe::Paint::default();
        paint.set_blend_mode(skia_safe::BlendMode::Src);
        for &(y0, y1, dy) in &spans(th, row, cut_y) {
            for &(x0, x1, dx) in &spans(tw, column, cut_x) {
                let src = SkRect::from_ltrb(
                    (x0 + dx) as f32,
                    (y0 + dy) as f32,
                    (x1 + dx) as f32,
                    (y1 + dy) as f32,
                );
                let dst = SkRect::from_ltrb(x0 as f32, y0 as f32, x1 as f32, y1 as f32);
                canvas.draw_image_rect(
                    &full.image,
                    Some((&src, skia_safe::canvas::SrcRectConstraint::Strict)),
                    dst,
                    &paint,
                );
            }
        }
    }
    let scale_x = iw as f32 / full.width;
    let scale_y = ih as f32 / full.height;
    with_stretch_tiles(ShadowRaster {
        image: surface.image_snapshot(),
        width: tw as f32 / scale_x,
        height: th as f32 / scale_y,
        stretch,
        ..full
    })
}

/// Give a nine-slice template its repeat tiles ([`crate::shadow_cache::ShadowTiles`])
/// and store it in the canvas pixel format, without its empty margin. `None`
/// when the pixels cannot be read or an image cannot be allocated.
///
/// A shadow fades to nothing well before the edge of the filter's bounds (a
/// faint shadow reaches its last visible level at about half the blur's
/// reach), so the outer rows and columns of a template are fully
/// transparent. Blitting them changes nothing; they are left out of the
/// stored template and the raster's origin and size move in to match.
fn with_stretch_tiles(raster: ShadowRaster) -> Option<ShadowRaster> {
    use crate::shadow_cache::{ShadowTiles, SHADOW_TILE};
    let (w, h) = (raster.image.width(), raster.image.height());
    let (wide, tall) = (usize::try_from(w).ok()?, usize::try_from(h).ok()?);
    let tile = SHADOW_TILE as usize;
    let info = skia_safe::ImageInfo::new_n32_premul((w, h), None);
    // A template that already is tightly packed pixels of this format is
    // read where it lies and kept as it is: copying it out and back in only
    // leaves two freed buffers of its size behind.
    let in_place = raster.image.peek_pixels().filter(|pixmap| {
        pixmap.info() == &info && pixmap.row_bytes() == wide * 4 && pixmap.bytes().is_some()
    });
    let copied;
    let pixels: &[u8] = match in_place.as_ref().and_then(skia_safe::Pixmap::bytes) {
        Some(bytes) => bytes,
        None => {
            let mut read = vec![0u8; wide.checked_mul(tall)?.checked_mul(4)?];
            if !raster.image.read_pixels(
                &info,
                &mut read,
                wide * 4,
                (0, 0),
                skia_safe::image::CachingHint::Disallow,
            ) {
                return None;
            }
            copied = read;
            &copied
        }
    };
    let image_of = |(w, h): (usize, usize), bytes: &[u8]| -> Option<skia_safe::Image> {
        let info = skia_safe::ImageInfo::new_n32_premul(
            (i32::try_from(w).ok()?, i32::try_from(h).ok()?),
            None,
        );
        skia_safe::images::raster_from_data(&info, skia_safe::Data::new_copy(bytes), w * 4)
    };
    let column = raster
        .stretch
        .0
        .and_then(|c| usize::try_from(c).ok())
        .filter(|&c| c < wide);
    let row = raster
        .stretch
        .1
        .and_then(|r| usize::try_from(r).ok())
        .filter(|&r| r < tall);
    // The part of the template with any shadow in it, widened to hold the
    // stretch column and row. An all-transparent template is kept whole.
    let (left, top, right, bottom) = {
        let (mut left, mut top, mut right, mut bottom) = (wide, tall, 0usize, 0usize);
        for (y, line) in pixels.chunks_exact(wide * 4).enumerate() {
            let (texels, _) = line.as_chunks::<4>();
            let Some(first) = texels.iter().position(|texel| texel[3] != 0) else {
                continue;
            };
            let last = texels
                .iter()
                .rposition(|texel| texel[3] != 0)
                .unwrap_or(first);
            left = left.min(first);
            right = right.max(last + 1);
            top = top.min(y);
            bottom = y + 1;
        }
        if right <= left {
            (0, 0, wide, tall)
        } else {
            let (left, right) = column.map_or((left, right), |c| (left.min(c), right.max(c + 1)));
            let (top, bottom) = row.map_or((top, bottom), |r| (top.min(r), bottom.max(r + 1)));
            (left, top, right, bottom)
        }
    };
    let whole = (left, top, right, bottom) == (0, 0, wide, tall);
    let trimmed;
    let pixels: &[u8] = if whole {
        pixels
    } else {
        let mut kept = Vec::with_capacity((right - left) * (bottom - top) * 4);
        for line in pixels.chunks_exact(wide * 4).take(bottom).skip(top) {
            kept.extend_from_slice(&line[left * 4..right * 4]);
        }
        trimmed = kept;
        &trimmed
    };
    // Template pixels per logical pixel, before the size changes.
    let per_logical = (w as f32 / raster.width, h as f32 / raster.height);
    let (wide, tall) = (right - left, bottom - top);
    let (column, row) = (column.map(|c| c - left), row.map(|r| r - top));
    let pixel = |x: usize, y: usize| -> [u8; 4] {
        let at = (y * wide + x) * 4;
        [pixels[at], pixels[at + 1], pixels[at + 2], pixels[at + 3]]
    };
    let across = match column {
        Some(c) => {
            let bytes: Vec<u8> = (0..tall)
                .flat_map(|y| std::iter::repeat_n(pixel(c, y), tile))
                .flatten()
                .collect();
            Some(image_of((tile, tall), &bytes)?)
        }
        None => None,
    };
    let down = match row {
        Some(r) => {
            let line = &pixels[r * wide * 4..(r + 1) * wide * 4];
            Some(image_of((wide, tile), &line.repeat(tile))?)
        }
        None => None,
    };
    let centre = match (column, row) {
        (Some(c), Some(r)) => Some(image_of((tile, tile), &pixel(c, r).repeat(tile * tile))?),
        _ => None,
    };
    let image = if in_place.is_some() && whole {
        raster.image.clone()
    } else {
        image_of((wide, tall), pixels)?
    };
    drop(in_place);
    let moved = (i32::try_from(left).ok()?, i32::try_from(top).ok()?);
    let stretch_at = |at: Option<usize>| at.and_then(|at| i32::try_from(at).ok());
    Some(ShadowRaster {
        image,
        off_x: raster.off_x + moved.0 as f32 / per_logical.0,
        off_y: raster.off_y + moved.1 as f32 / per_logical.1,
        width: wide as f32 / per_logical.0,
        height: tall as f32 / per_logical.1,
        origin_px: (
            raster.origin_px.0.checked_add(moved.0)?,
            raster.origin_px.1.checked_add(moved.1)?,
        ),
        stretch: (stretch_at(column), stretch_at(row)),
        tiles: ShadowTiles {
            across,
            down,
            centre,
        },
    })
}

/// The rect or rounded rect a casting path traces, if it is one (`true` for
/// a plain rect). Ovals count only where `ovals` is set (the GPU analytic
/// route; the CPU template needs straight edges to stretch).
fn casting_rrect(path: &skia_safe::Path, ovals: bool) -> Option<(skia_safe::RRect, bool)> {
    if path.is_inverse_fill_type() {
        return None;
    }
    if let Some(rrect) = path.is_rrect() {
        return Some((rrect, false));
    }
    if let Some((rect, _, _)) = path.is_rect() {
        return Some((skia_safe::RRect::new_rect(rect), true));
    }
    if ovals {
        return path
            .is_oval()
            .map(|oval| (skia_safe::RRect::new_oval(oval), false));
    }
    None
}

/// Whether `canvas` records for a GPU context: a Graphite recorder.
fn canvas_is_gpu(canvas: &skia_safe::Canvas) -> bool {
    #[cfg(feature = "graphite")]
    {
        canvas.recorder().is_some()
    }
    #[cfg(not(feature = "graphite"))]
    {
        let _ = canvas;
        false
    }
}

/// The GPU drop shadow of a rect / rounded rect / oval: two plain `drawRRect`
/// calls Ganesh renders analytically (the blurred one through
/// `GrRRectBlurEffect` / `GrRectBlurEffect` — a small cached profile, no
/// offscreen layer, no CPU raster).
///
/// It reproduces the drop-shadow filter graph of [`draw_shadow_direct`]:
///
/// * `spread` is the filter's INPUT morphology. A square dilate / erode of
///   radius `r` moves a rounded rect's edges by `r` and keeps its corner
///   radii (Minkowski sum / difference with a square), and Skia rounds the
///   radius to whole device pixels — so the body is the rect outset by the
///   device-rounded spread with the same radii; an erode past the box leaves
///   nothing to draw, as it does in the filter.
/// * The shadow is the body blurred (sigma = `blur`, in local units, scaled by
///   the CTM like the filter's), offset by `offset`, through the filter's
///   `SrcIn` colour filter: the input was drawn in `color` (alpha `a`), so
///   the shadow's alpha is `a · a`.
/// * The body is then drawn in `color` over its shadow (the filter's merge;
///   two source-over draws compose exactly like the merged layer).
///
/// `scale` is the uniform device scale of the (axis-aligned) CTM.
fn draw_shadow_analytic(
    canvas: &skia_safe::Canvas,
    rrect: &skia_safe::RRect,
    shadow: &Shadow,
    scale: f32,
) {
    let spread = if shadow.spread.is_finite() {
        shadow.spread
    } else {
        0.0
    };
    let delta = crate::snap::snap_edge(spread, scale);
    let rect = rrect.rect().with_outset((delta, delta));
    if !(rect.width() > 0.0 && rect.height() > 0.0) {
        return;
    }
    let body = skia_safe::RRect::new_rect_radii(rect, rrect.radii_ref());
    let color = paint_convert::to_color4f(shadow.color);
    let mut halo = skia_safe::Paint::default();
    halo.set_anti_alias(true);
    halo.set_color4f(
        skia_safe::Color4f::new(color.r, color.g, color.b, color.a * color.a),
        None,
    );
    let sigma = shadow.blur.max(0.0);
    if sigma > 0.0 {
        halo.set_mask_filter(skia_safe::MaskFilter::blur(
            skia_safe::BlurStyle::Normal,
            sigma,
            true,
        ));
    }
    canvas.draw_rrect(body.with_offset((shadow.offset.x, shadow.offset.y)), &halo);
    let mut fill = skia_safe::Paint::default();
    fill.set_anti_alias(true);
    fill.set_color4f(color, None);
    canvas.draw_rrect(body, &fill);
}

/// GAPS G73 — how a CPU-canvas shadow is cached: the key, the template's
/// stretch column / row measured from the box's left / top edge in device px,
/// and how many device px shorter than this box the template is.
struct ShadowEntryPlan {
    key: ShadowKey,
    slice: (Option<i32>, Option<i32>),
    extra: (i32, i32),
    /// Built by [`build_shadow_template`] (a rect or uniform-radius rounded
    /// rect): the key then names the template box, not the casting box, so
    /// every box with the same corners, appearance and sub-pixel edges shares
    /// one entry.
    generated: bool,
}

/// Plan the cache entry for a CPU-canvas shadow (see [`crate::ShadowCache`]).
///
/// A rect / rounded rect becomes a nine-slice template when an axis is long
/// enough: `reach` device px from each edge covers everything an edge or
/// corner influences (corner radius, spread, offset, the blur's 3-sigma
/// support, anti-aliasing and the sub-pixel phase), so in a box at least
/// `2·reach + 1` px long the column `reach` px in from the left edge has
/// nothing but straight edge in its neighbourhood — and so does every column
/// out to `reach` px before the right edge: all those columns are equal. The
/// template drops a WHOLE number of them (`extra`, leaving `2·reach + 1` px
/// plus the box's own fraction, so the right edge keeps its sub-pixel phase);
/// the blit re-inserts `extra` copies of the stretch column. Rows likewise. The key names the
/// box's own device size (see [`cut_shadow_template`] for why a template is
/// never shared across sizes) but not its position.
fn plan_shadow_entry(
    skia_path: &skia_safe::Path,
    shadow: &Shadow,
    scale: f32,
    phase: (f32, f32),
    slicing: bool,
) -> ShadowEntryPlan {
    let full = || ShadowEntryPlan {
        key: ShadowKey::build(
            shadow,
            scale,
            skia_path.count_verbs(),
            skia_path
                .points()
                .iter()
                .flat_map(|p| [p.x, p.y])
                .chain([phase.0, phase.1]),
        ),
        slice: (None, None),
        extra: (0, 0),
        generated: false,
    };
    let Some((rrect, plain)) = casting_rrect(skia_path, false).filter(|_| slicing) else {
        return full();
    };
    let radii = rrect.radii_ref();
    let max_radius = radii.iter().fold(0.0f32, |m, v| m.max(v.x).max(v.y));
    let spread = if shadow.spread.is_finite() {
        shadow.spread.abs()
    } else {
        0.0
    };
    let blur = (3.0 * shadow.blur.max(0.0) * scale).ceil();
    let reach = |offset: f32| -> Option<i32> {
        let r = ((max_radius + spread + offset.abs()) * scale).ceil() + blur + 3.0;
        (r.is_finite() && r < 1.0e6).then_some(r as i32)
    };
    // (stretch distance, extra px) along one axis of `len` logical px.
    let axis = |len: f32, reach: Option<i32>| -> (Option<i32>, i32) {
        let device = len * scale;
        match reach {
            Some(k) if device.is_finite() && device >= (2 * k + 1) as f32 => {
                let extra =
                    (device.floor() as i64 - i64::from(2 * k + 1)).min(i64::from(i32::MAX)) as i32;
                (Some(k), extra)
            }
            _ => (None, 0),
        }
    };
    let rect = *rrect.rect();
    let (slice_x, extra_x) = axis(rect.width(), reach(shadow.offset.x));
    let (slice_y, extra_y) = axis(rect.height(), reach(shadow.offset.y));
    let generated = radii.iter().all(|v| v.x == radii[0].x && v.y == radii[0].x);
    let radii = [
        radii[0].x, radii[0].y, radii[1].x, radii[1].y, radii[2].x, radii[2].y, radii[3].x,
        radii[3].y,
    ];
    // A generated template is exact for any box it stretches to, so its key
    // names the template box (whole dropped pixels removed): the sub-pixel
    // edges stay in the key, the box length does not.
    let size = if generated {
        (
            rect.width() * scale - extra_x as f32,
            rect.height() * scale - extra_y as f32,
        )
    } else {
        (rect.width() * scale, rect.height() * scale)
    };
    ShadowEntryPlan {
        key: ShadowKey::template(shadow, scale, radii, size, phase, plain),
        slice: (slice_x, slice_y),
        extra: (extra_x, extra_y),
        generated,
    }
}

/// The CPU shadow of a rect / uniform-radius rounded rect, built straight
/// from the geometry at template size ([`super::shadow_template`]): `slice` /
/// `extra` as planned by [`plan_shadow_entry`] (the template box is `extra`
/// whole device px shorter than the casting box on a sliced axis). `None`
/// for any other path or degenerate geometry; the caller then draws the
/// shadow directly, uncached.
fn build_shadow_template(
    skia_path: &skia_safe::Path,
    shadow: &Shadow,
    scale: f32,
    phase: (f32, f32),
    slice: (Option<i32>, Option<i32>),
    extra: (i32, i32),
) -> Option<ShadowRaster> {
    let (rrect, _) = casting_rrect(skia_path, false)?;
    let radii = rrect.radii_ref();
    let radius = radii[0].x;
    if radii.iter().any(|v| v.x != radius || v.y != radius) {
        return None;
    }
    let rect = *rrect.rect();
    let spread = if shadow.spread.is_finite() {
        (shadow.spread * scale).round()
    } else {
        0.0
    };
    let sigma = shadow.blur.max(0.0) * scale;
    let spec = super::shadow_template::Spec {
        size: (
            rect.width() * scale - slice.0.map_or(0, |_| extra.0) as f32,
            rect.height() * scale - slice.1.map_or(0, |_| extra.1) as f32,
        ),
        radius: radius * scale,
        phase,
        spread,
        offset: (shadow.offset.x * scale, shadow.offset.y * scale),
        sigma,
        color: shadow.color,
    };
    // The stretch column must sit where only straight edge reaches it: the
    // corner, spread, offset and the blur's whole extent.
    let needed = |offset: f32| {
        ((radius + spread.abs() / scale + offset.abs()) * scale).ceil() as i64
            + i64::from(super::shadow_template::blur_reach(sigma))
            + 2
    };
    if slice
        .0
        .is_some_and(|k| i64::from(k) < needed(shadow.offset.x))
        || slice
            .1
            .is_some_and(|k| i64::from(k) < needed(shadow.offset.y))
    {
        return None;
    }
    let raster = super::shadow_template::build(&spec, super::rounded_coverage::rrect_coverage)?;
    let (w, h) = (raster.size.0 as i32, raster.size.1 as i32);
    let stretch = (
        slice.0.map(|k| k - raster.origin.0),
        slice.1.map(|k| k - raster.origin.1),
    );
    if stretch.0.is_some_and(|c| c < 0 || c >= w) || stretch.1.is_some_and(|r| r < 0 || r >= h) {
        return None;
    }
    let info = skia_safe::ImageInfo::new(
        (w, h),
        skia_safe::ColorType::RGBA8888,
        skia_safe::AlphaType::Premul,
        None,
    );
    let image = skia_safe::images::raster_from_data(
        &info,
        skia_safe::Data::new_copy(&raster.pixels),
        raster.size.0 * 4,
    )?;
    with_stretch_tiles(ShadowRaster {
        image,
        off_x: raster.origin.0 as f32 / scale,
        off_y: raster.origin.1 as f32 / scale,
        width: w as f32 / scale,
        height: h as f32 / scale,
        origin_px: raster.origin,
        stretch,
        tiles: Default::default(),
    })
}

/// Blit a nine-slice template at device origin `(x, y)` (whole px),
/// re-inserting `extra` copies of its stretch column / row. Draws in DEVICE
/// space (the matrix is reset for the duration).
///
/// Every piece is a whole image drawn 1:1 under a clip to its cell: the four
/// corners from the template itself, the stretched parts from its repeat
/// tiles. (A whole image at a whole-pixel offset is the canvas's plain row
/// copy; a source sub-rectangle or a scaled draw is sampled pixel by pixel,
/// with the same result at four times the cost.)
///
/// `holes` are whole-pixel device rects left undrawn (see
/// [`knock_out_holes`]).
pub(super) fn blit_shadow_template(
    canvas: &skia_safe::Canvas,
    raster: &ShadowRaster,
    (x, y): (f32, f32),
    extra: (i32, i32),
    holes: &[skia_safe::IRect],
) {
    use crate::shadow_cache::SHADOW_TILE;
    // Cells along one axis, template-relative: (from, to, shift). `shift` is
    // where the template sits for a 1:1 cell, `None` for the repeated cell.
    let cells = |len: i32, stretch: Option<i32>, extra: i32| -> Vec<(i32, i32, Option<i32>)> {
        match stretch {
            Some(c) if extra > 0 && c >= 0 && c < len => vec![
                (0, c + 1, Some(0)),
                (c + 1, c + 1 + extra, None),
                (c + 1 + extra, len + extra, Some(extra)),
            ],
            _ => vec![(0, len, Some(0))],
        }
    };
    let tiles = &raster.tiles;
    let columns = cells(
        raster.image.width(),
        raster.stretch.0.filter(|_| tiles.across.is_some()),
        extra.0,
    );
    let rows = cells(
        raster.image.height(),
        raster.stretch.1.filter(|_| tiles.down.is_some()),
        extra.1,
    );
    let (x, y) = (x as i32, y as i32);
    let count = canvas.save();
    canvas.reset_matrix();
    for hole in holes {
        canvas.clip_rect(
            SkRect::from(*hole),
            Some(skia_safe::ClipOp::Difference),
            Some(false),
        );
    }
    // Past the outermost pixel with any shadow in it the template changes
    // nothing: those pixels are not visited.
    if let Some(ink) = super::shadow_flat::ink_bounds(&raster.image) {
        let end = |cells: &[(i32, i32, Option<i32>)]| cells.last().map_or(0, |cell| cell.1);
        let longer = (
            end(&columns) - raster.image.width(),
            end(&rows) - raster.image.height(),
        );
        // A stretch repeats one column (row): everything after it moves out
        // by the added length, and the repeat is as empty as that column.
        let span = |low: i32, high: i32, stretch: Option<i32>, longer: i32| match stretch {
            Some(at) if longer > 0 => (
                if at < low { low + longer } else { low },
                if at < high { high + longer } else { high },
            ),
            _ => (low, high),
        };
        let across = span(ink.left, ink.right, raster.stretch.0, longer.0);
        let down = span(ink.top, ink.bottom, raster.stretch.1, longer.1);
        canvas.clip_irect(
            skia_safe::IRect::from_ltrb(
                x.saturating_add(across.0),
                y.saturating_add(down.0),
                x.saturating_add(across.1),
                y.saturating_add(down.1),
            ),
            None,
        );
    }
    let Some(visible) = canvas.device_clip_bounds() else {
        canvas.restore_to_count(count);
        return;
    };
    let paint = skia_safe::Paint::default();
    // First repeat position at or before `from` that reaches `visible_from`.
    let first = |from: i32, visible_from: i32| {
        from.saturating_add(
            (visible_from.saturating_sub(from).max(0) / SHADOW_TILE).saturating_mul(SHADOW_TILE),
        )
    };
    for &(y0, y1, shift_y) in &rows {
        for &(x0, x1, shift_x) in &columns {
            let cell = skia_safe::IRect::from_ltrb(
                x.saturating_add(x0),
                y.saturating_add(y0),
                x.saturating_add(x1),
                y.saturating_add(y1),
            );
            let Some(seen) = skia_safe::IRect::intersect(&cell, &visible) else {
                continue;
            };
            if holes.iter().any(|hole| {
                hole.left <= cell.left
                    && hole.top <= cell.top
                    && hole.right >= cell.right
                    && hole.bottom >= cell.bottom
            }) {
                continue;
            }
            let (image, repeat_x, repeat_y) = match (shift_x, shift_y) {
                (Some(_), Some(_)) => (Some(&raster.image), false, false),
                (None, Some(_)) => (tiles.across.as_ref(), true, false),
                (Some(_), None) => (tiles.down.as_ref(), false, true),
                (None, None) => (tiles.centre.as_ref(), true, true),
            };
            let Some(image) = image else { continue };
            let inner = canvas.save();
            canvas.clip_irect(cell, None);
            let left = match shift_x {
                Some(shift) => x.saturating_add(shift),
                None => first(cell.left, seen.left),
            };
            let top = match shift_y {
                Some(shift) => y.saturating_add(shift),
                None => first(cell.top, seen.top),
            };
            let mut at_y = top;
            loop {
                let mut at_x = left;
                loop {
                    canvas.draw_image(image, (at_x as f32, at_y as f32), Some(&paint));
                    at_x = at_x.saturating_add(SHADOW_TILE);
                    if !repeat_x || at_x >= seen.right {
                        break;
                    }
                }
                at_y = at_y.saturating_add(SHADOW_TILE);
                if !repeat_y || at_y >= seen.bottom {
                    break;
                }
            }
            canvas.restore_to_count(inner);
        }
    }
    canvas.restore_to_count(count);
}

/// Blit a shadow: the blended templates of `over` copied onto their pixels
/// ([`RasterSurface::shadow_over_flats`]), the shadow's own template blended
/// everywhere else. Nothing is drawn inside `holes`.
pub(super) fn blit_shadow_parts(
    canvas: &skia_safe::Canvas,
    shadow: &super::surface::DeferredShadow,
    holes: &[skia_safe::IRect],
    over: &[super::surface::ShadowOverFlat],
) {
    if over.is_empty() {
        blit_shadow_template(canvas, &shadow.raster, shadow.origin, shadow.extra, holes);
        return;
    }
    let region = |pieces: &[skia_safe::IRect]| {
        let mut region = skia_safe::Region::new();
        for piece in pieces {
            region.op_rect(*piece, skia_safe::region::RegionOp::Union);
        }
        region
    };
    let mut copied = skia_safe::Region::new();
    for (blended, pieces) in over {
        let pieces = region(pieces);
        copied.op_region(&pieces, skia_safe::region::RegionOp::Union);
        canvas.save();
        canvas.clip_region(&pieces, None);
        // The pieces lie outside the first hole only: every other pixel of
        // theirs must be written.
        blit_shadow_template(
            canvas,
            blended,
            shadow.origin,
            shadow.extra,
            &holes[..holes.len().min(1)],
        );
        canvas.restore();
    }
    canvas.save();
    canvas.clip_region(&copied, Some(skia_safe::ClipOp::Difference));
    blit_shadow_template(canvas, &shadow.raster, shadow.origin, shadow.extra, holes);
    canvas.restore();
}

/// The device pixels an opaque rounded-rect fill of `rect` is about to cover
/// completely, as up to two whole-pixel rects (the full-width band between
/// the corner rows and the full-height band between the corner columns),
/// each pulled in one more pixel. Whatever was drawn there just before the
/// fill cannot be seen, so a shadow under it need not be drawn there. Empty
/// unless the matrix is a positive uniform scale plus translation.
fn knock_out_holes(
    canvas: &skia_safe::Canvas,
    rect: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    radius: f32,
) -> Vec<skia_safe::IRect> {
    let mut m9 = [0.0f32; 9];
    canvas.local_to_device_as_3x3().get_9(&mut m9);
    let scale = m9[0];
    let plain = m9[1] == 0.0
        && m9[3] == 0.0
        && m9[4] == scale
        && m9[6] == 0.0
        && m9[7] == 0.0
        && m9[8] == 1.0
        && scale.is_finite()
        && scale > 0.0;
    if !plain {
        return Vec::new();
    }
    let radius = f64::from(rect.normalized_corner_radius(radius).max(0.0)) * f64::from(scale);
    let left = f64::from(m9[2]) + f64::from(scale) * f64::from(rect.origin.x);
    let top = f64::from(m9[5]) + f64::from(scale) * f64::from(rect.origin.y);
    let right = left + f64::from(scale) * f64::from(rect.size.width);
    let bottom = top + f64::from(scale) * f64::from(rect.size.height);
    let limit = f64::from(1 << 24);
    if ![left, top, right, bottom, radius]
        .iter()
        .all(|v| v.is_finite() && v.abs() < limit)
    {
        return Vec::new();
    }
    // f32 device edges can differ from these by rounding: far less than the
    // extra pixel.
    let inner = |from: f64, to: f64| ((from.ceil() as i32) + 1, (to.floor() as i32) - 1);
    let (x0, x1) = inner(left, right);
    let (y0, y1) = inner(top, bottom);
    let (cx0, cx1) = inner(left + radius, right - radius);
    let (cy0, cy1) = inner(top + radius, bottom - radius);
    [
        skia_safe::IRect::from_ltrb(x0, cy0, x1, cy1),
        skia_safe::IRect::from_ltrb(cx0, y0, cx1, y1),
    ]
    .into_iter()
    .filter(|hole| hole.left < hole.right && hole.top < hole.bottom)
    .collect()
}

// w7-02: one run-origin decision, before integer window placement. This
// changes no shaping, glyph advances, layout, hit test or caret geometry.
// Query the actual backend directly: no extra counted drawing acquisition.
fn paragraph_origin<T: SkiaTarget>(
    target: &mut T,
    origin: openapp_geo::space::Point<openapp_geo::space::Committed>,
) -> openapp_geo::space::Point<openapp_geo::space::Committed> {
    if !target.on_pixel_grid() {
        return origin;
    }
    let Some(canvas) = target.canvas() else {
        return origin;
    };
    let matrix = canvas.local_to_device_as_3x3();
    assert!(
        !matrix.has_perspective(),
        "paragraph-origin: unsupported perspective transform"
    );
    assert!(
        matrix.is_finite() && origin.x.is_finite() && origin.y.is_finite(),
        "paragraph-origin: non-finite transform or origin"
    );
    let mut values = [0.0; 9];
    matrix.get_9(&mut values);
    let [a, b, tx, c, d, ty, _, _, _] = values.map(f64::from);
    let determinant = a * d - b * c;
    assert!(
        determinant.is_finite() && determinant != 0.0,
        "paragraph-origin: singular transform"
    );
    // Integer translation never participates in the rounding decision. Use
    // double arithmetic here so adding a large window offset cannot choose
    // the neighbouring subpixel bin; final native coordinates remain f32.
    let (phase_x, phase_y) = (tx - tx.floor(), ty - ty.floor());
    let x = (a * f64::from(origin.x) + b * f64::from(origin.y) + phase_x).round() - phase_x;
    let y = (c * f64::from(origin.x) + d * f64::from(origin.y) + phase_y).round() - phase_y;
    let snapped = openapp_geo::space::Point::new(
        ((d * x - b * y) / determinant) as f32,
        ((a * y - c * x) / determinant) as f32,
    );
    assert!(
        snapped.x.is_finite() && snapped.y.is_finite(),
        "paragraph-origin: unrepresentable snapped origin"
    );
    snapped
}

// Recognize only the geometry supported by the one rounded recipe. This
// does not change path material mapping or turn inverse fills into interiors.
fn rounded_path_geometry(
    path: &skia_safe::Path,
) -> Option<(openapp_geo::space::Rect<openapp_geo::space::Committed>, f32)> {
    if path.is_inverse_fill_type() {
        return None;
    }
    let (rect, radius) = if let Some((rect, true, _)) = path.is_rect() {
        (rect, 0.0)
    } else if let Some(rrect) = path.is_rrect() {
        if !rrect.is_simple() {
            return None;
        }
        let radii = rrect.simple_radii();
        if radii.x != radii.y {
            return None;
        }
        (*rrect.rect(), radii.x)
    } else if let Some(rect) = path.is_oval() {
        if rect.width() != rect.height() {
            return None;
        }
        (rect, rect.width() * 0.5)
    } else {
        return None;
    };
    Some((
        openapp_geo::space::Rect::new(rect.left, rect.top, rect.width(), rect.height()),
        radius,
    ))
}

// Hidden from the documented surface: `SkiaTarget` is crate-private, so a
// rendered `impl<T: SkiaTarget>` line would name a trait no reader can name.
#[doc(hidden)]
impl<T: SkiaTarget> crate::painter::sealed::Painter for T {
    #[cfg(feature = "__runtime-internal")]
    fn prepare_overlay_target(&mut self, _permit: crate::__private::CompositionPermit) -> bool {
        self.settle_fills();
        SkiaTarget::prepare_overlay_target(self)
    }
    #[cfg(feature = "__runtime-internal")]
    fn is_overlay_target(&self, _permit: crate::__private::CompositionPermit) -> bool {
        SkiaTarget::is_overlay_target(self)
    }
    #[cfg(feature = "__runtime-internal")]
    fn ink_begin(&mut self, _permit: crate::__private::CompositionPermit) -> bool {
        SkiaTarget::ink_begin(self)
    }
    #[cfg(feature = "__runtime-internal")]
    fn ink_owner(
        &mut self,
        _permit: crate::__private::CompositionPermit,
        owner: u64,
        phase: crate::ink::InkPhase,
        bounds: Option<openapp_geo::space::Rect<openapp_geo::space::Committed>>,
    ) {
        if let Some(watch) = self.ink_watch() {
            watch.owner(owner, phase, bounds);
        }
    }
    #[cfg(feature = "__runtime-internal")]
    fn ink_scope(&mut self, _permit: crate::__private::CompositionPermit, key: Option<u64>) {
        let direct = self.ink_direct();
        if let Some(watch) = self.ink_watch() {
            match key {
                Some(key) => watch.scope_begin(key, direct),
                None => watch.scope_end(),
            }
        }
    }
    #[cfg(feature = "__runtime-internal")]
    fn ink_pinned(&mut self, _permit: crate::__private::CompositionPermit, on: bool) {
        if let Some(watch) = self.ink_watch() {
            watch.pinned(on);
        }
    }
    #[cfg(feature = "__runtime-internal")]
    fn ink_take(
        &mut self,
        _permit: crate::__private::CompositionPermit,
    ) -> Option<Vec<crate::ink::InkEvent>> {
        // The tree has painted: whatever is still owed is visible.
        self.settle_fills();
        self.ink_watch().map(super::ink_watch::InkWatch::take)
    }
    #[cfg(feature = "__runtime-internal")]
    fn shift_pixels(
        &mut self,
        _permit: crate::__private::CompositionPermit,
        rect: crate::ink::DeviceRect,
        dx: i32,
        dy: i32,
    ) -> bool {
        self.settle_fills();
        SkiaTarget::shift_store(self, rect, dx, dy)
    }
    #[cfg(feature = "__runtime-internal")]
    fn record_material(
        &mut self,
        _permit: crate::__private::CompositionPermit,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        radius: f32,
        material: crate::BackdropMaterial,
        group_opacity: Option<f32>,
    ) -> bool {
        note_ink(self, super::ink_watch::InkShape::Unknown);
        SkiaTarget::record_material(self, bounds, radius, material, group_opacity)
    }

    #[cfg(all(
        feature = "__wgpu-core",
        any(target_os = "macos", windows, target_os = "linux")
    ))]
    #[cfg(feature = "__runtime-internal")]
    fn record_viewport(
        &mut self,
        viewport: &crate::__private::compositor::Viewport,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) -> bool {
        self.settle_fills();
        SkiaTarget::record_viewport(self, viewport, bounds)
    }
}
/// ONE blanket impl — ALL the Skia drawing-method bodies, written ONCE (the
/// single source of truth). Any `SkiaTarget` becomes a complete `Painter`.
/// Hidden from the documented surface: `SkiaTarget` is crate-private, and an
/// app only ever holds a `&mut dyn Painter` the framework hands it.
#[doc(hidden)]
impl<T: SkiaTarget> Painter for T {
    fn annotate_link(
        &mut self,
        rect: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        url: &str,
    ) {
        self.vector_link(
            SkRect::from_xywh(
                rect.origin.x,
                rect.origin.y,
                rect.size.width,
                rect.size.height,
            ),
            url,
        );
    }
    fn annotate_destination_link(
        &mut self,
        rect: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        destination: crate::PdfDestination,
    ) {
        self.vector_destination_link(
            SkRect::from_xywh(
                rect.origin.x,
                rect.origin.y,
                rect.size.width,
                rect.size.height,
            ),
            destination,
        );
    }
    fn annotate_destination(
        &mut self,
        point: openapp_geo::space::Point<openapp_geo::space::Committed>,
        destination: crate::PdfDestination,
    ) {
        self.vector_destination((point.x, point.y).into(), destination);
    }

    fn save(&mut self) {
        if let Some(watch) = self.ink_watch() {
            watch.save();
        }
        #[cfg(all(
            feature = "__wgpu-core",
            any(target_os = "macos", windows, target_os = "linux")
        ))]
        self.record_state(crate::__private::compositor::StateOp::Save);
        if let Some(canvas) = self.canvas() {
            canvas.save();
        }
    }

    fn restore(&mut self) {
        if let Some(watch) = self.ink_watch() {
            watch.restore();
        }
        #[cfg(all(
            feature = "__wgpu-core",
            any(target_os = "macos", windows, target_os = "linux")
        ))]
        self.record_state(crate::__private::compositor::StateOp::Restore);
        let parts = self.draw_parts();
        if let Some(canvas) = parts.canvas {
            canvas.restore();
            let depth = canvas.save_count();
            parts.rounded_coverage.restore_clips(depth);
            self.damage_restored(depth);
        }
        self.vector_restored();
    }

    fn translate(&mut self, dx: f32, dy: f32) {
        if let Some(watch) = self.ink_watch() {
            watch.concat([1.0, 0.0, 0.0, 1.0, dx, dy]);
        }
        #[cfg(all(
            feature = "__wgpu-core",
            any(target_os = "macos", windows, target_os = "linux")
        ))]
        self.record_state(crate::__private::compositor::StateOp::Translate(dx, dy));
        if let Some(canvas) = self.canvas() {
            canvas.translate(skia_safe::Vector::new(dx, dy));
        }
    }

    fn scale(&mut self, sx: f32, sy: f32) {
        if let Some(watch) = self.ink_watch() {
            watch.concat([sx, 0.0, 0.0, sy, 0.0, 0.0]);
        }
        #[cfg(all(
            feature = "__wgpu-core",
            any(target_os = "macos", windows, target_os = "linux")
        ))]
        self.record_state(crate::__private::compositor::StateOp::Scale(sx, sy));
        if let Some(canvas) = self.canvas() {
            canvas.scale((sx, sy));
        }
    }

    fn rotate(&mut self, radians: f32) {
        if let Some(watch) = self.ink_watch() {
            let (sin, cos) = radians.sin_cos();
            watch.concat([cos, sin, -sin, cos, 0.0, 0.0]);
        }
        #[cfg(all(
            feature = "__wgpu-core",
            any(target_os = "macos", windows, target_os = "linux")
        ))]
        self.record_state(crate::__private::compositor::StateOp::Rotate(radians));
        if let Some(canvas) = self.canvas() {
            // skia_safe::Canvas::rotate takes degrees, not radians.
            let degrees = radians.to_degrees();
            canvas.rotate(degrees, None);
        }
    }

    fn concat(&mut self, transform: Affine) {
        if let Some(watch) = self.ink_watch() {
            watch.concat(transform.as_array());
        }
        #[cfg(all(
            feature = "__wgpu-core",
            any(target_os = "macos", windows, target_os = "linux")
        ))]
        self.record_state(crate::__private::compositor::StateOp::Concat(transform));
        if let Some(canvas) = self.canvas() {
            // openapp Affine `[a, b, c, d, e, f]` applies the point as
            // `x' = a·x + c·y + e`, `y' = b·x + d·y + f` (Affine::transform_point).
            // skia_safe::Matrix::new_all is row-major
            // `(scaleX skewX transX / skewY scaleY transY / persp…)` applying
            // `x' = scaleX·x + skewX·y + transX`, so the mapping is
            // scaleX=a, skewX=c, transX=e, skewY=b, scaleY=d, transY=f.
            // A single Canvas::concat applies the WHOLE matrix exactly — no
            // TRS decomposition, so rotation/scale/shear all survive.
            let [a, b, c, d, e, f] = transform.as_array();
            let m = skia_safe::Matrix::new_all(a, c, e, b, d, f, 0.0, 0.0, 1.0);
            canvas.concat(&m);
        }
    }

    fn clip_rect(&mut self, rect: openapp_geo::space::Rect<openapp_geo::space::Committed>) {
        if let Some(watch) = self.ink_watch() {
            watch.clip_rect(rect);
        }
        #[cfg(all(
            feature = "__wgpu-core",
            any(target_os = "macos", windows, target_os = "linux")
        ))]
        self.record_state(crate::__private::compositor::StateOp::ClipRect(rect));
        self.vector_clip(SkRect::from_xywh(
            rect.origin.x,
            rect.origin.y,
            rect.size.width,
            rect.size.height,
        ));
        let tie_outset = if self.on_pixel_grid() {
            1.0 / 1024.0
        } else {
            0.0
        };
        if let Some(canvas) = self.canvas() {
            // A hard (non-AA) clip rounds each edge to a pixel boundary with
            // `floor(x + 0.5)`: at exactly half a pixel that SHRINKS a left /
            // top edge but GROWS a right / bottom one, so a clip and its RTL
            // mirror (`x ↦ W - x`) cover different pixels. The outset makes an
            // edge at half a pixel round outward on every side, which mirrors;
            // any other fraction rounds as before.
            let r = SkRect::from_xywh(
                rect.origin.x - tie_outset,
                rect.origin.y - tie_outset,
                rect.size.width + 2.0 * tie_outset,
                rect.size.height + 2.0 * tie_outset,
            );
            canvas.clip_rect(r, None, None);
        }
    }

    fn clip_rrect(
        &mut self,
        rect: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        radius: f32,
    ) {
        if let Some(watch) = self.ink_watch() {
            watch.clip_rrect(rect, radius);
        }
        #[cfg(all(
            feature = "__wgpu-core",
            any(target_os = "macos", windows, target_os = "linux")
        ))]
        self.record_state(crate::__private::compositor::StateOp::ClipRRect(
            rect, radius,
        ));
        self.vector_clip(SkRect::from_xywh(
            rect.origin.x,
            rect.origin.y,
            rect.size.width,
            rect.size.height,
        ));
        let base = SkiaTarget::entry_save_count(self);
        let parts = self.draw_parts();
        if let Some(canvas) = parts.canvas {
            parts
                .rounded_coverage
                .clip_at_depth(canvas, rect, radius, base);
        }
    }

    fn fill_rect(
        &mut self,
        rect: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        paint: &Paint,
    ) {
        let flat = match paint {
            Paint::Solid(color) if color.a() == 255 => Some(*color),
            _ => None,
        };
        let ramp = match paint {
            Paint::LinearGradient(gradient)
                if gradient.stops.iter().all(|(_, color)| color.a() == 255) =>
            {
                Some(gradient)
            }
            _ => None,
        };
        let logged = log_ink(
            self,
            super::ink_watch::InkShape::Fill {
                rect,
                radius: 0.0,
                opaque: flat.is_some() || ramp.is_some(),
            },
        );
        // A translucent colour over pixels that are still held back leaves
        // them held, in the colour it gives them.
        let tint = match paint {
            Paint::Solid(color) if (1..255).contains(&color.a()) => {
                tint_held(self, rect, 0.0, *color)
            }
            _ => Tint::No,
        };
        let around_inner = match tint {
            Tint::Whole => {
                let parts = self.draw_parts();
                *parts.fill_pixel_count = parts
                    .fill_pixel_count
                    .saturating_add(rect_area_pixels(rect));
                return;
            }
            Tint::Inner(inner) => Some(inner),
            Tint::No => None,
        };
        // A fully transparent colour changes no pixel: it is logged like any
        // fill, and reaches nothing.
        if !matches!(paint, Paint::Solid(color) if color.a() == 0) {
            reach_fills(
                self,
                match around_inner {
                    Some(inner) => around(logged, inner),
                    None => logged,
                },
            );
        }
        // An opaque fill of whole pixels is written directly (a gradient) or
        // held back until its pixels are needed (either kind).
        let holding = self.may_hold_fills();
        if ramp.is_some() || (flat.is_some() && holding) {
            use super::deferred_fill::Ink;
            use super::gradient_fill;
            let damage = self.damage_pieces().to_vec();
            let parts = self.draw_parts();
            // One whole-pixel rectangle per piece of the clip, each with
            // its ink; `None` when this is not such a fill.
            let planned = parts.canvas.and_then(|canvas| {
                if parts.rounded_coverage.has_active_clip(canvas) {
                    return None;
                }
                let sk_rect = SkRect::from_xywh(
                    rect.origin.x,
                    rect.origin.y,
                    rect.size.width,
                    rect.size.height,
                );
                let areas = gradient_fill::areas(canvas, sk_rect, &damage)?;
                areas
                    .into_iter()
                    .map(|area| match (flat, ramp) {
                        (Some(color), _) => {
                            Some((area, Ink::Flat(gradient_fill::pixel(canvas, color))))
                        }
                        (None, Some(gradient)) => {
                            gradient_fill::ramp(canvas, gradient, (area.left, area.top))
                                .map(|ramp| (area, Ink::Ramp(ramp)))
                        }
                        (None, None) => None,
                    })
                    .collect::<Option<Vec<_>>>()
            });
            match planned {
                // A gradient that covers no pixel is done; a flat colour
                // goes on to the layer bookkeeping below.
                Some(pieces) if pieces.is_empty() => {
                    if ramp.is_some() {
                        return;
                    }
                }
                Some(pieces) => {
                    // Every piece is held back or written (one too small
                    // to be worth holding is written); if one can be
                    // neither, the general route below draws the whole fill.
                    let mut wrote = true;
                    for (area, ink) in pieces {
                        let held = holding && self.hold_fill(area, ink.clone());
                        wrote &= held
                            || match (&ink, flat, self.draw_parts().canvas) {
                                (Ink::Ramp(ramp), _, Some(canvas)) => {
                                    gradient_fill::write_ramp(canvas, area, ramp)
                                }
                                (Ink::Flat(_), Some(color), Some(canvas)) => {
                                    gradient_fill::write_flat(canvas, area, color);
                                    true
                                }
                                _ => false,
                            };
                        if !wrote {
                            break;
                        }
                    }
                    if wrote {
                        let parts = self.draw_parts();
                        *parts.fill_pixel_count = parts
                            .fill_pixel_count
                            .saturating_add(rect_area_pixels(rect));
                        return;
                    }
                }
                None => {}
            }
        }
        let single = self
            .layers()
            .last()
            .is_some_and(|layer| matches!(layer.replay, LayerReplay::Empty));
        // P4.5 — route gradient paints through the GradientCache so
        // hello-window / Toolbar / Toast / Badge backgrounds amortize
        // shader compilation across frames. [`DrawParts`] hands back the
        // gradient cache + the canvas + the counter as disjoint borrows so
        // the careful no-alias discipline of the original
        // `&mut self.gradient_cache` / `&mut self.raster` is preserved.
        let parts = self.draw_parts();
        let sk_paint = paint_convert::normalized_fill_paint(
            paint,
            parts.gradient_cache,
            Some(rect),
            &parts
                .canvas
                .map_or_else(skia_safe::Matrix::new_identity, |canvas| {
                    canvas.local_to_device_as_3x3()
                }),
            parts.effect_cache,
        );
        if let Some(canvas) = parts.canvas {
            let r = SkRect::from_xywh(
                rect.origin.x,
                rect.origin.y,
                rect.size.width,
                rect.size.height,
            );
            match around_inner {
                Some(inner) => draw_around(canvas, inner, || {
                    parts.rounded_coverage.submit(canvas, |canvas| {
                        canvas.draw_rect(r, &sk_paint);
                    });
                }),
                None => parts.rounded_coverage.submit(canvas, |canvas| {
                    canvas.draw_rect(r, &sk_paint);
                }),
            }
            // P1.8.8 outcome-trace: accumulate fill-pixel count.
            *parts.fill_pixel_count = parts
                .fill_pixel_count
                .saturating_add(rect_area_pixels(rect));
        }
        if single
            && let Paint::Solid(color) = paint
            && let Some(layer) = self.layers().last_mut()
        {
            layer.replay = LayerReplay::Solid {
                rect,
                radius: None,
                color: *color,
            };
        }
    }

    fn fill_rrect(
        &mut self,
        rect: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        radius: f32,
        paint: &Paint,
    ) {
        let opaque = matches!(paint, Paint::Solid(color) if color.a() == 255);
        // A fully transparent colour changes no pixel: it is logged like any
        // fill, and reaches nothing.
        let unseen = matches!(paint, Paint::Solid(color) if color.a() == 0);
        let shadow = self.take_deferred_shadow();
        // An opaque fill replaces every pixel it fully covers, so the shadow
        // issued just before it is not drawn there.
        let holes = match (&shadow, opaque) {
            (Some(_), true) => self
                .canvas()
                .map(|canvas| knock_out_holes(canvas, rect, radius))
                .unwrap_or_default(),
            _ => Vec::new(),
        };
        // Where the shadow lands on a flat background that is still held
        // back, it is copied ready blended and the background never written.
        let shadow_over = match &shadow {
            Some(shadow) => self.shadow_over_flats(shadow, holes.first().copied()),
            None => Vec::new(),
        };
        if let Some(shadow) = &shadow {
            // An opaque box knocks its own interior out of the shadow.
            let inset = radius.max(0.0);
            let inner = openapp_geo::space::Rect::new(
                rect.origin.x + inset,
                rect.origin.y + inset,
                rect.size.width - 2.0 * inset,
                rect.size.height - 2.0 * inset,
            );
            let shape = if opaque && inner.size.width > 0.0 && inner.size.height > 0.0 {
                super::ink_watch::InkShape::Around(inner)
            } else {
                super::ink_watch::InkShape::Unknown
            };
            // The shadow is a blit of known extent: it reaches no further.
            let (direct, reach) = log_ink(self, shape);
            let reach = reach.and_then(|(outer, hole, cover)| {
                Some((outer.intersection(shadow.reach())?, hole, cover))
            });
            reach_fills(self, (direct, reach));
        }
        let logged = log_ink(
            self,
            super::ink_watch::InkShape::Fill {
                rect,
                radius,
                opaque,
            },
        );
        // A translucent colour over pixels that are still held back leaves
        // them held, in the colour it gives them.
        let tint = match paint {
            Paint::Solid(color) if shadow.is_none() && (1..255).contains(&color.a()) => {
                tint_held(self, rect, radius.max(0.0), *color)
            }
            _ => Tint::No,
        };
        let around_inner = match tint {
            Tint::Whole => {
                let parts = self.draw_parts();
                *parts.fill_pixel_count = parts
                    .fill_pixel_count
                    .saturating_add(rect_area_pixels(rect));
                return;
            }
            Tint::Inner(inner) => Some(inner),
            Tint::No => None,
        };
        if !unseen {
            reach_fills(
                self,
                match around_inner {
                    Some(inner) => around(logged, inner),
                    None => logged,
                },
            );
        }
        if let Some(shadow) = shadow
            && let Some(canvas) = self.canvas()
        {
            // The shadow issued just before this fill, on this canvas and
            // under this canvas state.
            blit_shadow_parts(canvas, &shadow, &holes, &shadow_over);
        }
        // An opaque colour is held back where it covers whole pixels: all of
        // a square fill on the pixel grid, the inside of any other.
        let around_inner = match paint {
            Paint::Solid(color) if opaque => {
                match hold_solid(self, rect, radius.max(0.0), *color) {
                    Tint::Whole => {
                        let parts = self.draw_parts();
                        *parts.fill_pixel_count = parts
                            .fill_pixel_count
                            .saturating_add(rect_area_pixels(rect));
                        return;
                    }
                    Tint::Inner(inner) => Some(inner),
                    Tint::No => None,
                }
            }
            _ => around_inner,
        };
        let single = self
            .layers()
            .last()
            .is_some_and(|layer| matches!(layer.replay, LayerReplay::Empty));
        let parts = self.draw_parts();
        if let Some(canvas) = parts.canvas {
            let (coverage, gradients, effects) = (
                parts.rounded_coverage,
                parts.gradient_cache,
                parts.effect_cache,
            );
            let mut draw = || coverage.draw_fill(canvas, rect, radius, paint, gradients, effects);
            match around_inner {
                Some(inner) => draw_around(canvas, inner, &mut draw),
                None => draw(),
            }
            *parts.fill_pixel_count = parts
                .fill_pixel_count
                .saturating_add(rect_area_pixels(rect));
        }
        if single
            && let Paint::Solid(color) = paint
            && let Some(layer) = self.layers().last_mut()
        {
            layer.replay = LayerReplay::Solid {
                rect,
                radius: Some(radius),
                color: *color,
            };
        }
    }

    fn stroke_rect(
        &mut self,
        rect: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        paint: &Paint,
        stroke: &Stroke,
    ) {
        note_ink(
            self,
            super::ink_watch::InkShape::Stroke {
                rect,
                radius: 0.0,
                width: stroke.width,
            },
        );
        let parts = self.draw_parts();
        if let Some(canvas) = parts.canvas {
            let sk_paint = paint_convert::normalized_stroke_paint(
                paint,
                stroke,
                parts.gradient_cache,
                &canvas.local_to_device_as_3x3(),
                parts.effect_cache,
            );
            let r = SkRect::from_xywh(
                rect.origin.x,
                rect.origin.y,
                rect.size.width,
                rect.size.height,
            );
            parts.rounded_coverage.submit(canvas, |canvas| {
                canvas.draw_rect(r, &sk_paint);
            });
        }
    }

    fn stroke_rrect(
        &mut self,
        rect: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        radius: f32,
        paint: &Paint,
        stroke: &Stroke,
    ) {
        if !matches!(stroke.pattern, crate::StrokePattern::Solid)
            && rect.normalized_corner_radius(radius) > 0.0
        {
            // A dashed or dotted rounded outline has no analytic recipe; it
            // strokes the path, as any patterned path does.
            return self.stroke_path(&Path::rounded_rect(rect, radius), paint, stroke);
        }
        note_ink(
            self,
            super::ink_watch::InkShape::Stroke {
                rect,
                radius,
                width: stroke.width,
            },
        );
        let radius = rect.normalized_corner_radius(radius);
        let parts = self.draw_parts();
        if let Some(canvas) = parts.canvas {
            parts.rounded_coverage.draw(
                canvas,
                rect,
                radius,
                paint,
                stroke,
                (parts.gradient_cache, parts.effect_cache),
            );
        }
    }

    fn fill_path(&mut self, path: &Path, paint: &Paint) {
        note_ink(self, super::ink_watch::InkShape::Unknown);
        // P4.5 — route gradient paints through the GradientCache.
        let parts = self.draw_parts();
        // `dest = None`: a path is not a rectangle, so there is no
        // well-defined image-fill mapping (§D2) — image paints on a path
        // fall through to the base-color fallback.
        let sk_paint = paint_convert::normalized_fill_paint(
            paint,
            parts.gradient_cache,
            None,
            &parts
                .canvas
                .map_or_else(skia_safe::Matrix::new_identity, |canvas| {
                    canvas.local_to_device_as_3x3()
                }),
            parts.effect_cache,
        );
        if let (Some(canvas), Some(skia_path)) = (parts.canvas, path.skia.as_ref()) {
            // P1.8.8 outcome-trace: capture path bounds BEFORE the draw
            // call so the cost is the bounds query (cheap) rather than
            // a per-fragment count. The bounds box is the conservative
            // upper bound for filled pixels — adequate for the
            // "invisible-widget" silent-failure detector.
            let bounds = skia_path.compute_tight_bounds();
            if let Some((rect, radius)) = rounded_path_geometry(skia_path) {
                parts
                    .rounded_coverage
                    .draw_shape(canvas, rect, radius, None, sk_paint);
            } else {
                parts.rounded_coverage.submit(canvas, |canvas| {
                    canvas.draw_path(skia_path, &sk_paint);
                });
            }
            let area = (bounds.width().abs().ceil() as u64)
                .saturating_mul(bounds.height().abs().ceil() as u64);
            *parts.fill_pixel_count = parts.fill_pixel_count.saturating_add(area);
        }
    }

    fn stroke_path(&mut self, path: &Path, paint: &Paint, stroke: &Stroke) {
        note_ink(self, super::ink_watch::InkShape::Unknown);
        let parts = self.draw_parts();
        if let (Some(canvas), Some(skia_path)) = (parts.canvas, path.skia.as_ref()) {
            let sk_paint = paint_convert::normalized_stroke_paint(
                paint,
                stroke,
                parts.gradient_cache,
                &canvas.local_to_device_as_3x3(),
                parts.effect_cache,
            );
            parts.rounded_coverage.submit(canvas, |canvas| {
                canvas.draw_path(skia_path, &sk_paint);
            });
        }
    }

    fn fill_circle(
        &mut self,
        center: openapp_geo::space::Point<openapp_geo::space::Committed>,
        radius: f32,
        paint: &Paint,
    ) {
        note_ink(self, super::ink_watch::InkShape::Unknown);
        // P4.5 — route gradient paints through the GradientCache.
        let parts = self.draw_parts();
        // `dest = None`: a circle is not a rectangle (§D2) — image paints
        // on a circle fall through to the base-color fallback.
        let sk_paint = paint_convert::normalized_fill_paint(
            paint,
            parts.gradient_cache,
            None,
            &parts
                .canvas
                .map_or_else(skia_safe::Matrix::new_identity, |canvas| {
                    canvas.local_to_device_as_3x3()
                }),
            parts.effect_cache,
        );
        if let Some(canvas) = parts.canvas {
            let circle = openapp_geo::space::Rect::new(
                center.x - radius,
                center.y - radius,
                radius * 2.0,
                radius * 2.0,
            );
            parts
                .rounded_coverage
                .draw_shape(canvas, circle, radius, None, sk_paint);
            // P1.8.8 outcome-trace: accumulate fill-pixel count using
            // the bounding-box of the circle (conservative upper
            // bound; adequate for the invisible-widget detector).
            let area = ((radius * 2.0).abs().ceil() as u64).saturating_pow(2);
            *parts.fill_pixel_count = parts.fill_pixel_count.saturating_add(area);
        }
    }

    fn draw_recorded_paragraph(
        &mut self,
        paragraph: &crate::RecordedParagraph,
        origin: openapp_geo::space::Point<openapp_geo::space::Committed>,
    ) {
        // Every recorded command logs its own ink as it is replayed.
        let origin = paragraph_origin(self, origin);
        paragraph.replay_skia(self, origin);
        let parts = self.draw_parts();
        *parts.glyph_count = parts
            .glyph_count
            .saturating_add(paragraph.replay_glyph_count());
        *parts.fill_pixel_count = parts
            .fill_pixel_count
            .saturating_add(paragraph.replay_fill_pixel_count());
    }

    fn draw_paragraph(
        &mut self,
        paragraph: &dyn Paragraph,
        origin: openapp_geo::space::Point<openapp_geo::space::Committed>,
    ) {
        // All four routes share the origin decision and immutable replay.
        self.draw_recorded_paragraph(&paragraph.recorded(), origin);
    }

    fn draw_image(
        &mut self,
        image: &Image,
        dst: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        let vector = self.is_vector();
        // An opaque image on whole pixels is a copy of rows (see
        // `image_fill`), and covers its rectangle like an opaque fill.
        let direct = if vector || dst.size.width <= 0.0 || dst.size.height <= 0.0 {
            None
        } else {
            let parts = self.draw_parts();
            match (parts.canvas, image.skia.as_ref()) {
                (Some(canvas), Some(image)) if !parts.rounded_coverage.has_active_clip(canvas) => {
                    super::image_fill::plan(
                        canvas,
                        image,
                        SkRect::from_xywh(
                            dst.origin.x,
                            dst.origin.y,
                            dst.size.width,
                            dst.size.height,
                        ),
                        parts.effect_cache,
                    )
                }
                _ => None,
            }
        };
        if let Some(direct) = direct {
            note_ink(
                self,
                super::ink_watch::InkShape::Fill {
                    rect: dst,
                    radius: 0.0,
                    opaque: true,
                },
            );
            if let Some(canvas) = self.draw_parts().canvas {
                direct.draw(canvas);
            }
            return;
        }
        // An image stays inside its rectangle, like a fill.
        note_ink(
            self,
            super::ink_watch::InkShape::Fill {
                rect: dst,
                radius: 0.0,
                opaque: false,
            },
        );
        if image.skia.is_none() && self.reject_vector_operation("image without decoded pixels") {
            return;
        }
        if dst.size.width <= 0.0 || dst.size.height <= 0.0 {
            return;
        }
        let parts = self.draw_parts();
        if let (Some(canvas), Some(image)) = (parts.canvas, image.skia.as_ref()) {
            let rect =
                SkRect::from_xywh(dst.origin.x, dst.origin.y, dst.size.width, dst.size.height);
            // An image placed past the pixel grid has no whole pixel to start
            // on; it maps natively through the transform, as in PDF.
            let matrix = canvas.local_to_device_as_3x3();
            if vector || !paint_convert::image_placeable(dst, &matrix) {
                // Preserve the source image in PDF instead of rasterizing a
                // device-normalized shader over the destination clip.
                canvas.draw_image_rect(image, None, rect, &skia_safe::Paint::default());
                return;
            }
            let paint =
                paint_convert::normalized_image_paint(image, dst, &matrix, parts.effect_cache);
            parts.rounded_coverage.submit(canvas, |canvas| {
                canvas.draw_rect(rect, &paint);
            });
        }
    }

    /// **Cache-aware override.** Consults the per-window
    /// [`crate::ImageCache`] via
    /// [`crate::ImageCache::get_or_decode`]; on hit, paints the cached
    /// decoded [`Image`] and skips the caller's decoder; on miss,
    /// invokes the decoder, inserts the result, and paints. The
    /// [`crate::ImageCache::hit_count`] / [`crate::ImageCache::miss_count`]
    /// counters are incremented internally; production callers consume
    /// them via [`WindowPainterState::image_cache()`].
    ///
    /// On decoder error the painter falls through to a no-op paint
    /// (the [`crate::Image::error_placeholder`] surface has no Skia
    /// backing, so `draw_image_rect` is never called). This matches
    /// the documented contract for `Image::error_placeholder` paint
    /// behavior.
    fn draw_image_cached(
        &mut self,
        key: ImageHash,
        decoder: &dyn Fn() -> Result<Image, ImageDecodeError>,
        dst: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        // Run get_or_decode against the cache; on miss invoke the
        // closure. On any error from the decoder, fall through to the
        // error_placeholder + no-op paint.
        match self.image_cache().get_or_decode(key, decoder) {
            Ok(image) => {
                // The cache returns a cheap owned handle, including when the
                // image is too heavy to retain for the next draw.
                self.draw_image(&image, dst);
            }
            Err(_) => {
                self.reject_vector_operation("image decoding failed or is pending");
                // Decode failure / Url-pending placeholder. The widget
                // paint path is responsible for falling back to its
                // own placeholder (Avatar → initials; Image → no-op).
            }
        }
    }

    fn push_layer(&mut self, opacity: f32) {
        // Nothing drawn into the layer touches what is under it: only its
        // composition does, when it is popped.
        if let Some(watch) = self.ink_watch() {
            watch.save();
        }
        if self.push_vector_layer(opacity) {
            return;
        }
        let parent_replay = self.layers().last().map(|layer| layer.replay);
        let Some(canvas) = self.canvas() else {
            return;
        };
        let dimensions = canvas.base_layer_size();
        let parent_depth = canvas.save_count();
        let clip = canvas.device_clip_bounds();
        let matrix = canvas.local_to_device();
        let confined = clip
            .and_then(|bounds| {
                skia_safe::IRect::intersect(
                    &bounds,
                    &skia_safe::IRect::from_wh(dimensions.width, dimensions.height),
                )
            })
            .unwrap_or_else(skia_safe::IRect::new_empty);
        // Nothing can be drawn under an empty clip (a translucent widget
        // scrolled out of view, or outside the damage): such a layer gets a
        // one-pixel backing instead of a buffer the size of the window, and
        // is neither scanned, composed nor pooled.
        let culled = confined.is_empty();
        let scratch = &mut self.draw_parts().rounded_coverage.layer_scratch;
        let reusable = scratch.enabled() && !culled;
        // The backing covers the clip, not the window: a layer's content
        // lies inside the clip it was pushed under. `origin` is where the
        // backing's first pixel sits on the surface under it.
        let (origin, size) = if culled {
            ((0, 0), (1, 1))
        } else if reusable {
            super::layer_scratch::backing(confined, (dimensions.width, dimensions.height))
        } else {
            ((0, 0), (dimensions.width, dimensions.height))
        };
        let info = skia_safe::ImageInfo::new_n32_premul(size, None);
        // A pooled surface is already transparent. Its clip and matrix sit
        // one save above its base level so they can be removed afterwards;
        // the depth numbering below comes out the same either way, also for
        // a parent that has no save of its own.
        let pooled = if reusable { scratch.take(size) } else { None };
        let was_pooled = pooled.is_some();
        let mut surface = pooled.unwrap_or_else(|| {
            let mut surface = self
                .canvas()
                .and_then(|canvas| canvas.new_surface(&info, None))
                .expect("painter-layer: receiving backend refused layer allocation");
            surface.canvas().clear(skia_safe::Color::TRANSPARENT);
            surface
        });
        let raster = was_pooled || surface.peek_pixels().is_some();
        let layer_canvas = surface.canvas();
        if reusable {
            layer_canvas.save();
        }
        // The clip and the matrix in the backing's own pixel grid.
        let confined = confined.with_offset((-origin.0, -origin.1));
        if culled {
            layer_canvas.clip_rect(SkRect::new_empty(), None, Some(false));
        } else {
            layer_canvas.clip_rect(SkRect::from(confined), None, Some(false));
        }
        let matrix = if origin == (0, 0) {
            matrix
        } else {
            skia_safe::M44::concat(
                &skia_safe::M44::translate(-origin.0 as f32, -origin.1 as f32, 0.0),
                &matrix,
            )
        };
        layer_canvas.set_matrix(&matrix);
        // Virtual depth stays monotonic across the owned receiving surfaces.
        while layer_canvas.save_count() <= parent_depth {
            layer_canvas.save();
        }
        let scratch = (reusable && raster).then_some(confined);
        self.draw_parts().rounded_coverage.begin_layer(parent_depth);
        // Creating a child does not draw into or alter the parent's canvas.
        if let (Some(replay), Some(parent)) = (parent_replay, self.layers().last_mut()) {
            parent.replay = replay;
        }
        self.layers().push(NativeLayer {
            surface,
            opacity,
            parent_depth,
            replay: LayerReplay::Empty,
            scratch,
            culled,
            origin,
        });
    }

    fn pop_layer(&mut self) {
        if let Some(watch) = self.ink_watch() {
            watch.restore();
        }
        if self.pop_vector_layer() {
            return;
        }
        let mut layer = self
            .layers()
            .pop()
            .expect("painter-layer: pop without matching push");
        // The layer is composited onto what is under it, inside the clip it
        // was pushed under: held-back pixels there are due first.
        if self.ink_direct() {
            match self.canvas().map(|canvas| canvas.device_clip_bounds()) {
                Some(Some(clip)) => self.fills_reached((
                    crate::ink::DeviceRect::new(clip.left, clip.top, clip.right, clip.bottom),
                    None,
                    None,
                )),
                // An empty clip: nothing is composited.
                Some(None) => {}
                None => self.settle_fills(),
            }
        }
        let parent_replay = self.layers().last().map(|parent| parent.replay);
        // Raster backing: what the layer actually drew. `Some(None)` is a
        // layer without ink; `None` is a backing that cannot be scanned.
        let ink = if layer.culled {
            Some(None)
        } else {
            layer.scratch.and_then(|within| {
                // A canvas unwound below the level holding the push-time clip may
                // have drawn anywhere: treat the surface as opaque to us.
                if layer.surface.canvas().save_count() < 2 {
                    return None;
                }
                let pixels = layer.surface.peek_pixels()?;
                Some(super::layer_scratch::ink_bounds(
                    pixels.bytes()?,
                    pixels.row_bytes(),
                    within,
                ))
            })
        };
        let parts = self.draw_parts();
        parts.rounded_coverage.end_layer(layer.parent_depth);
        // A single solid primitive at unit opacity is exactly the same
        // composition operation on the parent. Submit its owned declaration
        // there to avoid an intermediate RGBA8 quantization. No callback,
        // destination-reading effect, child state change or multi-draw group
        // can enter this route. The owned receiving surface remains real.
        if layer.opacity == 1.0
            && let LayerReplay::Solid {
                rect,
                radius,
                color,
            } = layer.replay
        {
            if let Some(canvas) = parts.canvas {
                let material = Paint::Solid(color);
                if let Some(radius) = radius {
                    parts.rounded_coverage.draw_fill(
                        canvas,
                        rect,
                        radius,
                        &material,
                        parts.gradient_cache,
                        parts.effect_cache,
                    );
                } else {
                    let paint = paint_convert::normalized_fill_paint(
                        &material,
                        parts.gradient_cache,
                        Some(rect),
                        &canvas.local_to_device_as_3x3(),
                        parts.effect_cache,
                    );
                    parts.rounded_coverage.submit(canvas, |canvas| {
                        canvas.draw_rect(
                            SkRect::from_xywh(
                                rect.origin.x,
                                rect.origin.y,
                                rect.size.width,
                                rect.size.height,
                            ),
                            &paint,
                        );
                    });
                }
            }
            // Propagate only into an otherwise empty parent; two children
            // must keep group coverage at composition. Do not count this
            // private submission as another public fill operation.
            let replay = layer.replay;
            // Before the propagation: reaching the pool counts as an access
            // of the parent.
            recycle_layer(
                &mut self.draw_parts().rounded_coverage.layer_scratch,
                layer,
                ink,
            );
            if matches!(parent_replay, Some(LayerReplay::Empty))
                && let Some(parent) = self.layers().last_mut()
            {
                parent.replay = replay;
            }
            return;
        }
        if ink != Some(None)
            && let Some(canvas) = parts.canvas
        {
            let origin = layer.origin;
            let image = layer.surface.image_snapshot();
            let mut paint = skia_safe::Paint::default();
            paint.set_alpha_f(layer.opacity);
            parts.rounded_coverage.submit(canvas, |canvas| {
                let count = canvas.save();
                canvas.reset_matrix();
                if let Some(Some(ink)) = ink {
                    // Outside the ink every source pixel is transparent
                    // black: blending it changes nothing.
                    canvas.clip_rect(SkRect::from(ink.with_offset(origin)), None, Some(false));
                }
                canvas.draw_image(&image, (origin.0 as f32, origin.1 as f32), Some(&paint));
                canvas.restore_to_count(count);
            });
            // The snapshot shares the surface's pixels; it must be gone
            // before the surface is written again.
            drop(image);
        }
        recycle_layer(
            &mut self.draw_parts().rounded_coverage.layer_scratch,
            layer,
            ink,
        );
    }

    fn draw_shadow(&mut self, path: &Path, shadow: &Shadow) {
        // Logged now; the fills it reaches are written just before it is
        // drawn, which for a held-back blit is not here.
        let logged = log_ink(self, super::ink_watch::InkShape::Unknown);
        // ARCH §7.4: a shadow is the casting path drawn through Skia's
        // drop-shadow image filter (`draw_shadow_direct`, the reference look).
        // How it is RENDERED depends on the canvas:
        //
        // * GPU (Metal / Vulkan): a rect / rounded rect / oval is drawn as two
        //   analytic `drawRRect`s (`draw_shadow_analytic` — Ganesh blurs a
        //   rounded rect from a small cached profile, no layer); any other
        //   path, or a rotated / skewed / non-uniform matrix, goes through the
        //   image filter, which runs on the GPU. Never a CPU raster: on a GPU
        //   canvas that only bought a CPU blur, a full-size heap bitmap and a
        //   second copy uploaded as a texture.
        // * CPU (softbuffer / headless / vector): GAPS G73 — the filter's CPU
        //   blur re-ran from scratch on every paint, so a static chrome shadow
        //   under a whole-window repaint paid ~4 ms of
        //   `ThreeBoxApproxPass::blurSegment` every frame. The shadow is
        //   rasterized ONCE into the per-window [`ShadowCache`] (a nine-slice
        //   template for a rect / rounded rect, a full raster otherwise) and
        //   BLITTED on later paints.
        let Some(skia_path) = path.skia.as_ref() else {
            return;
        };
        // Read the device transform. The cached raster is built at DEVICE
        // resolution and the analytic route rounds the spread to device
        // pixels, so both engage ONLY for an axis-aligned uniform scale
        // (`scale(s)` + translation), which covers every real chrome shadow. A
        // rotated / skewed / non-uniform matrix (rare, e.g. a transformed
        // widget) falls through to the direct filter draw, which is always
        // correct.
        let m9 = match self.canvas() {
            Some(canvas) => {
                let mut buf = [0.0f32; 9];
                canvas.local_to_device_as_3x3().get_9(&mut buf);
                buf
            }
            None => return,
        };
        let (scale_x, skew_x, skew_y, scale_y) = (m9[0], m9[1], m9[3], m9[4]);
        let axis_aligned = skew_x.abs() <= 1e-4
            && skew_y.abs() <= 1e-4
            && (scale_x - scale_y).abs() <= 1e-4
            && scale_x.is_finite()
            && scale_x > 0.0;
        let gpu = self.replays_on_gpu() || self.draw_parts().canvas.is_some_and(canvas_is_gpu);
        if gpu || !axis_aligned {
            reach_fills(self, logged);
            let analytic = if gpu && axis_aligned {
                casting_rrect(skia_path, true)
            } else {
                None
            };
            let parts = self.draw_parts();
            if let Some(canvas) = parts.canvas {
                parts
                    .rounded_coverage
                    .submit(canvas, |canvas| match &analytic {
                        Some((rrect, _)) => draw_shadow_analytic(canvas, rrect, shadow, scale_x),
                        None => draw_shadow_direct(canvas, skia_path, shadow),
                    });
            }
            return;
        }
        let scale = scale_x;
        let (tx, ty) = (m9[2], m9[5]);
        // The casting box's logical top-left. `bounds` borrows `skia_path` (a
        // `&` param), NOT `self`, so it survives the `&mut self` cache borrow
        // below.
        let bounds = *skia_path.bounds();
        // The box's device top-left splits into a whole pixel (the blit
        // anchor) and a sub-pixel phase (1/64 px steps) the raster is drawn
        // at. Blitting a phase-0 raster at a fractional position would snap
        // the whole shadow to a pixel (half a pixel at `.5`, one way only, so
        // a shadow and its RTL mirror differed).
        // LLVM's Win64 scheduler can confuse a math libcall's CallResource
        // with a physical register when a later call has a stack bool argument
        // (llvm/llvm-project#233209). Keep phase math behind a call boundary
        // until the upstream scheduler fix ships in the pinned toolchain.
        #[cfg_attr(windows, inline(never))]
        fn split(device: f32) -> (f32, f32) {
            let whole = device.floor();
            let phase = ((device - whole) * 64.0).round() / 64.0;
            if phase >= 1.0 {
                (whole + 1.0, 0.0)
            } else {
                (whole, phase)
            }
        }
        let (anchor_x, phase_x) = split(tx + scale * bounds.left);
        let (anchor_y, phase_y) = split(ty + scale * bounds.top);
        // A vector page keeps one full raster per shadow (an image in the PDF,
        // as before); raster canvases cache rect / rounded-rect shadows as
        // nine-slice templates.
        let plan = plan_shadow_entry(
            skia_path,
            shadow,
            scale,
            (phase_x, phase_y),
            !self.is_vector(),
        );
        let raster = self.shadow_cache().get_or_build(plan.key, || {
            if plan.generated {
                return build_shadow_template(
                    skia_path,
                    shadow,
                    scale,
                    (phase_x, phase_y),
                    plan.slice,
                    plan.extra,
                );
            }
            let full = build_shadow_raster(skia_path, shadow, scale, (phase_x, phase_y))?;
            if plan.slice == (None, None) {
                return Some(full);
            }
            cut_shadow_template(full, plan.slice, plan.extra)
        });
        // A template blit outside a rounded clip is held back below; every
        // other route draws now.
        let holds = raster.is_some() && plan.extra != (0, 0) && {
            let parts = self.draw_parts();
            parts
                .canvas
                .is_some_and(|canvas| !parts.rounded_coverage.has_active_clip(canvas))
        };
        if !holds {
            reach_fills(self, logged);
        }
        let parts = self.draw_parts();
        let Some(canvas) = parts.canvas else { return };
        match raster {
            Some(raster) if plan.extra != (0, 0) => {
                let origin = (
                    anchor_x + raster.origin_px.0 as f32,
                    anchor_y + raster.origin_px.1 as f32,
                );
                if parts.rounded_coverage.has_active_clip(canvas) {
                    parts.rounded_coverage.submit(canvas, |canvas| {
                        blit_shadow_template(canvas, &raster, origin, plan.extra, &[])
                    });
                    return;
                }
                // Hold the blit back for one op: a widget draws its opaque
                // background right after its shadow, and `fill_rrect` then
                // skips the part of the shadow that fill hides (most of it).
                // Any other access to the surface draws it whole first.
                let held = self.defer_shadow(super::surface::DeferredShadow {
                    raster,
                    origin,
                    extra: plan.extra,
                });
                if held.is_some() {
                    // Not held after all: it is drawn here.
                    reach_fills(self, logged);
                }
                if let Some(shadow) = held
                    && let Some(canvas) = self.canvas()
                {
                    blit_shadow_template(canvas, &shadow.raster, shadow.origin, shadow.extra, &[]);
                }
            }
            Some(raster) => {
                // Destination in LOGICAL coords: the frame's `scale(scale)`
                // maps it back to the device-resolution raster 1:1 (device
                // width == raster width px), so an integer-aligned pure-scale
                // frame reproduces the fresh-blur pixels exactly.
                let dst = SkRect::from_xywh(
                    (anchor_x - tx) / scale + raster.off_x,
                    (anchor_y - ty) / scale + raster.off_y,
                    raster.width,
                    raster.height,
                );
                let paint = skia_safe::Paint::default();
                parts.rounded_coverage.submit(canvas, |canvas| {
                    canvas.draw_image_rect(&raster.image, None, dst, &paint);
                });
            }
            None => {
                // Offscreen rasterization declined (degenerate geometry /
                // no allocable surface / pathological footprint) — fall back
                // to the always-correct direct blur.
                parts.rounded_coverage.submit(canvas, |canvas| {
                    draw_shadow_direct(canvas, skia_path, shadow)
                });
            }
        }
    }

    /// **C1 (runtime-effect fill) — the Skia SkSL override.** Compiles
    /// `params.sksl` once per distinct source through the per-window
    /// [`EffectCache`] (fail-loud-once on a compile error), builds a runtime
    /// shader from the per-call uniforms with a rect-local coordinate matrix,
    /// and draws the rect. Degrades to the [`EffectParams::fallback`] solid fill
    /// on a compile failure OR a uniform-block size mismatch — never a Skia
    /// draw-time fault. The fill-pixel outcome-trace counter accumulates either
    /// way (a fallback fill still paints pixels).
    fn fill_rect_effect(
        &mut self,
        rect: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        params: &EffectParams,
    ) {
        note_ink(self, super::ink_watch::InkShape::Unknown);
        if self.reject_vector_operation("runtime shader") {
            return;
        }
        let parts = self.draw_parts();
        let effect_paint = paint_convert::build_effect_paint(params, parts.effect_cache, rect);
        if let Some(canvas) = parts.canvas {
            let r = SkRect::from_xywh(
                rect.origin.x,
                rect.origin.y,
                rect.size.width,
                rect.size.height,
            );
            match effect_paint {
                Some(sk_paint) => {
                    parts.rounded_coverage.submit(canvas, |canvas| {
                        canvas.draw_rect(r, &sk_paint);
                    });
                }
                None => {
                    // Compile failure / uniform mismatch / degenerate shader:
                    // visible fallback fill (the diagnostic was already emitted
                    // once by the EffectCache). Non-AA source-over solid, same
                    // as the trait default's `fill_rect(Solid(fallback))`.
                    let fallback = paint_convert::to_color4f(params.fallback);
                    let mut sk_paint = skia_safe::Paint::new(fallback, None);
                    sk_paint.set_anti_alias(false);
                    parts.rounded_coverage.submit(canvas, |canvas| {
                        canvas.draw_rect(r, &sk_paint);
                    });
                }
            }
            // P1.8.8 outcome-trace: accumulate fill-pixel count (either arm
            // painted the rect).
            *parts.fill_pixel_count = parts
                .fill_pixel_count
                .saturating_add(rect_area_pixels(rect));
        }
    }

    #[cfg(any(test, feature = "__test-support"))]
    fn cached_image_for_test(&mut self, key: ImageHash) -> Option<Image> {
        self.image_cache().peek_for_test(key)
    }

    #[cfg(any(feature = "__test-support", test))]
    fn native_geometry_for_test(&mut self) -> Option<crate::test_support::NativeGeometry> {
        let canvas = self.canvas()?;
        let mut matrix = [0.0; 9];
        canvas.local_to_device_as_3x3().get_9(&mut matrix);
        Some(crate::test_support::NativeGeometry {
            matrix,
            clip: canvas
                .device_clip_bounds()
                .map(|r| [r.left, r.top, r.right, r.bottom]),
            save_count: canvas.save_count(),
        })
    }

    // P1.8.8 outcome-trace overrides — read the per-Painter counters
    // populated by `fill_rect` / `fill_rrect` / `fill_path` /
    // `fill_circle` / `draw_paragraph`. The widget runtime
    // (`runtime.rs::paint_subtree`) samples these via the trait method
    // before+after each `widget.paint()` call to attribute per-widget
    // glyph and pixel emission to the `widget::paint` outcome-trace
    // event.
    fn glyph_count_since_frame_start(&self) -> u32 {
        SkiaTarget::glyph_count(self)
    }

    fn fill_pixel_count_since_frame_start(&self) -> u64 {
        SkiaTarget::fill_pixel_count(self)
    }

    /// **Active-clip clear override.** Map to `canvas.clear(color)`
    /// per the skia-safe `Canvas::clear` contract: "Fills clip with
    /// color `color` using `BlendMode::Src`" — every pixel inside the
    /// currently-active clip is replaced with `color`, ignoring blend
    /// modes and any prior pixel state.
    ///
    /// The runtime invokes this clear AFTER the multi-clip is
    /// applied; this lets partial-repaint frames clear only the
    /// damage region while preserving the rest of the canvas's prior
    /// pixels. When no damage tracking is active,
    /// the runtime invokes this with no clip, so it falls through to
    /// a full-canvas clear.
    ///
    /// **Partial-repaint on-screen-black fix (deferred-clear arm).** When
    /// the painter was built bypassing `Self::begin_frame_into` (e.g.
    /// the `for_test` / `build_test_painter` path, or `__sa48_*`), the
    /// fresh-surface full clear that production performs in
    /// `begin_frame_into` has NOT run yet. The backing `RasterSurface`
    /// still has its one-shot `needs_full_clear` arm set. On the first
    /// such `clear_active_clip` of the frame we must ADDITIONALLY establish
    /// the full-surface backdrop, not just the damage region — otherwise
    /// the off-damage area of a fresh/zero-init surface stays transparent
    /// black and renders as opaque black on screen.
    ///
    /// Order matters. We FIRST perform the normal clip-bounded
    /// `canvas.clear(color)` so the damage region is erased exactly as the
    /// deferred clear intends — this is load-bearing for the
    /// removal/erase-vacated-region path, which relies on the clip-bounded
    /// clear to wipe a removed widget's old pixels. We THEN briefly drop to
    /// the painter's frame-entry save depth (escaping the intersect-clip
    /// that `clip_to_damage_rects` installed) and paint a whole-surface
    /// backdrop with `BlendMode::DstOver` (paint-behind): it fills ONLY
    /// never-written (transparent) pixels and leaves any already-opaque
    /// content untouched — so a reused / persistent surface that already
    /// carries prior-frame pixels (the cross-frame-persistence / no-flicker
    /// / removal-erase contracts) is NOT blanked, while a genuinely fresh
    /// transparent backdrop IS filled. Finally we re-`save` back to the
    /// caller's depth so the save/restore balance the runtime relies on is
    /// preserved. The arm is consumed once, so subsequent frames take the
    /// plain clip-bounded path. In PRODUCTION this backdrop branch is never
    /// taken: `begin_frame_into` consumes the arm before `Runtime::paint`
    /// calls this, so the production deferred clear stays exactly
    /// clip-bounded and the damage clip is never dropped.
    fn clear_active_clip(&mut self, color: crate::Color) {
        // The frame's own clear lays one colour under everything, so it is
        // not ink; a widget clearing its clip is.
        if self.ink_watch().is_some_and(|watch| watch.has_owner()) {
            note_ink(self, super::ink_watch::InkShape::Unknown);
        }
        let c4f = skia_safe::Color4f::new(
            (color.r() as f32) / 255.0,
            (color.g() as f32) / 255.0,
            (color.b() as f32) / 255.0,
            (color.a() as f32) / 255.0,
        );

        // Read the per-surface arm + the frame-entry depth BEFORE borrowing
        // the surface mutably (all three are needed inside the branch below).
        let needs_full_clear = self.layers().is_empty() && SkiaTarget::needs_full_clear(self);
        let entry_save_count = SkiaTarget::entry_save_count(self);
        // **Bug-A** — the caller's most-recent damage clip path, captured by
        // `clip_to_damage_rects`. Cloned out here so the fresh-surface backdrop
        // branch can RE-APPLY it after escaping the clip (it re-borrows `self`
        // mutably for the re-clip, so the path must not hold a borrow of it).
        // `None` when the caller installed no damage clip this frame.
        let damage_clip_path = SkiaTarget::take_damage_clip_path(self);

        // An opaque clear of a plain rectangular clip is the first thing
        // everything else paints over: hold it back.
        if !needs_full_clear && color.a() == 255 && self.may_hold_fills() {
            use super::deferred_fill::Ink;
            let damage = self.damage_pieces().to_vec();
            let parts = self.draw_parts();
            let planned = parts.canvas.and_then(|canvas| {
                if parts.rounded_coverage.has_active_clip(canvas) {
                    return None;
                }
                let areas = super::gradient_fill::clip_areas(canvas, &damage)?;
                Some((areas, Ink::Flat(super::gradient_fill::pixel(canvas, color))))
            });
            if let Some((areas, ink)) = planned {
                // Each piece of the clip is held back, or cleared now when
                // it is too small to be worth holding. One small piece (a
                // status readout beside a large repaint) must not make the
                // whole clear be drawn.
                if !areas.is_empty() {
                    for area in areas {
                        let reach = crate::ink::DeviceRect::new(
                            area.left,
                            area.top,
                            area.right,
                            area.bottom,
                        );
                        self.fills_reached((reach, None, Some(reach)));
                        if !self.hold_fill(area, ink.clone())
                            && let Some(canvas) = self.draw_parts().canvas
                        {
                            super::gradient_fill::write_flat(canvas, area, color);
                        }
                    }
                    return;
                }
            }
        }

        let parts = self.draw_parts();
        if let Some(canvas) = parts.canvas {
            // (1) The normal clip-bounded clear — erases the damage region
            //     (the P3.9 deferred-clear behavior). On a fresh surface
            //     this also seeds the damage region with the opaque backdrop
            //     color so the DstOver below cannot re-touch it.
            parts.rounded_coverage.submit(canvas, |canvas| {
                canvas.clear(c4f);
            });

            // (2) Fresh/realloc'd surface on a non-`begin_frame_into`
            //     painter: ALSO establish the whole-surface backdrop so the
            //     OFF-damage transparent region is filled with the opaque
            //     backdrop color (the 8f7ab1d2e fresh-surface precondition).
            //
            // **Bug-A fix (paint-damage erasure) — INVARIANT: leave the
            // caller's save-stack AND effective clip EXACTLY as found.**
            //
            // The whole-surface backdrop must reach OFF-damage pixels, so it
            // has to escape the caller's damage clip. At HEAD the escape
            // `restore_to_count(entry_save_count)` + re-`save()` dropped that
            // clip and NEVER RE-APPLIED IT — so the subsequent `paint_subtree`
            // walk painted UNCLIPPED: a container intersecting the damage rect
            // filled its full opaque background over `skip_self`-skipped
            // off-damage statics (the header text), erasing them. The DstOver
            // paint-behind itself is harmless (it only fills transparent
            // pixels, so retained opaque content survives it); the ERASURE was
            // entirely the dropped clip leaking into the walk.
            //
            // The fix re-applies the caller's EXACT damage clip after the
            // backdrop, so the escape is invisible to the caller: same save
            // depth, same effective clip. `damage_clip_path` was captured by
            // the matching `clip_to_damage_rects` call (the same snapped,
            // AA-free `SkPath`); re-applying the SAME path — not a widened
            // bounding box — keeps the clip byte-identical to what the
            // `skip_self` rect-list decisions assume.
            if needs_full_clear {
                let caller_depth = canvas.save_count();
                let had_clip = caller_depth > entry_save_count;
                // Escape any active damage clip by dropping to the frame entry
                // depth. (No-op on the save stack when the caller pushed none.)
                canvas.restore_to_count(entry_save_count);
                // Paint-behind: fill never-written (transparent) pixels with the
                // backdrop color; leave already-opaque content intact (a
                // reused/persistent surface keeps its prior-frame pixels).
                let mut backdrop = skia_safe::Paint::default();
                backdrop.set_color4f(c4f, None);
                backdrop.set_blend_mode(skia_safe::BlendMode::DstOver);
                canvas.draw_paint(&backdrop);
                // Re-establish the caller's save depth (balance).
                while canvas.save_count() < caller_depth {
                    canvas.save();
                }
                // **Bug-A** — re-apply the caller's EXACT damage clip so the
                // subsequent widget walk stays confined to the damage region
                // (the clip we just escaped for the backdrop). Only when the
                // caller actually had a clip installed; on a full-repaint frame
                // (no caller clip) there is nothing to re-apply and the escape
                // was a pure no-op on the save stack. Applied INSIDE the
                // re-pushed save so the caller's `restore()` still cleans it up.
                if had_clip {
                    if let Some(path) = damage_clip_path.as_ref() {
                        if let Some(canvas) = self.canvas() {
                            canvas.clip_path(path, Some(skia_safe::ClipOp::Intersect), Some(false));
                        }
                    }
                }
            }
        }

        // Consume the one-shot arm (after the surface borrow is dropped).
        if needs_full_clear {
            let _ = SkiaTarget::take_needs_full_clear(self);
        }
    }

    /// **Multi-clip damage-rect override.** Intersect the active
    /// canvas clip with the union of `rects`, expressed as a single
    /// `SkPath` containing one `add_rect` per disjoint region.
    ///
    /// Empty input is a documented no-op (degenerates to baseline clip
    /// — the caller's decision NOT to clip is the encoded full-repaint
    /// signal, per the trait method's contract). For non-empty input,
    /// the implementation:
    ///
    /// 1. Builds an `skia_safe::Path` and adds each `Rect` via
    ///    `add_rect` — the path's region is the union of the
    ///    rectangles; the SHAPE is disjoint pieces.
    /// 2. Calls `canvas.clip_path(&path, ClipOp::Intersect, false)` —
    ///    `ClipOp::Intersect` is the LOAD-BEARING opcode: it composes
    ///    with the baseline whole-canvas clip from `begin_frame_into`
    ///    so off-canvas paint cannot leak. `ClipOp::Replace` would
    ///    discard the baseline (verified wrong by test #7's byte-
    ///    equality assertion under mutation).
    ///
    /// **Device-pixel-aligned, HARD (non-AA) clip (caret/hover 1px-seam
    /// fix).** Damage rects arrive in fractional LOGICAL coordinates
    /// (e.g. a caret sliver `h = 28.79998`). An anti-aliased clip on a
    /// fractional DEVICE edge produces a partial-alpha boundary row/col;
    /// `clear_active_clip`'s `canvas.clear` then honours that soft edge
    /// and leaves a 1px hairline against the retained (un-repainted)
    /// pixels — visible in dark mode under engaged partial repaint. So
    /// each rect's edges are first snapped OUT to whole device pixels
    /// (floor the min edge, ceil the max edge, in device space, rebuilt
    /// in logical space), and the clip is applied with anti-alias =
    /// `false`. With integer device edges, AA has no upside and only
    /// reintroduces the soft seam. Snapping OUTWARD keeps the clip a
    /// SUPERSET of the raw damage rects, so `skip_self` (which reads
    /// `DamageSet::bounding_rect`) stays consistent — no widget whose
    /// real damage is covered gets clipped away. The caret itself is
    /// NOT snapped at paint time (see `crate::snap`); only the DAMAGE
    /// CLIP aligns here.
    ///
    /// Skia supports multiple disjoint clip
    /// rects via `canvas.clip_path()` with a path containing the union
    /// of rectangles: one path; one `clip_path` call; multiple
    /// disjoint regions inside.
    ///
    /// **Save/restore is the caller's responsibility.** The
    /// `Runtime::paint` walk pairs `painter.save() / painter.restore()`
    /// around the entire widget walk so the multi-clip's state cannot
    /// leak across frames (verified by the entry-state snapshot
    /// assertion).
    fn clip_to_damage_rects(&mut self, rects: &[openapp_geo::Rect]) {
        // Empty input is a no-op — the caller signals full-repaint by
        // not invoking this method, OR by passing an empty slice.
        if rects.is_empty() {
            return;
        }
        if let Some(canvas) = self.canvas() {
            // Read the device scale from the canvas's local-to-device
            // matrix (same accessor the SA48 cross-frame-stability hook
            // uses): row-major `[sx, _, _, _, sy, _, _, _, _]`.
            let m = canvas.local_to_device_as_3x3();
            let mut m9 = [0.0f32; 9];
            m.get_9(&mut m9);
            let (sx, sy) = (m9[0], m9[4]);
            // Usable device scale = positive + finite on both axes.
            // Mirrors `crate::snap::scale_ok`. When degenerate (skew /
            // rotation / non-finite), pass each rect through UNSNAPPED.
            let scale_ok = sx.is_finite() && sx > 0.0 && sy.is_finite() && sy > 0.0;

            // Build one SkPath containing add_rect-per-disjoint-region.
            // The path's region is the union; the shape is the
            // individual rects (disjoint pieces).
            //
            // `PathBuilder` (not `Path::new`) is the skia-safe entry
            // point that exposes `add_rect`; the builder is finalized
            // via `detach()` into a `Path` for the `clip_path` call.
            let mut builder = skia_safe::PathBuilder::new();
            let mut added_any = false;
            // The same rectangles in device pixels, when every one of them
            // lands on whole pixels: scale and whole-pixel translation only.
            let whole_pixels = scale_ok
                && m9[1] == 0.0
                && m9[3] == 0.0
                && m9[2].fract() == 0.0
                && m9[5].fract() == 0.0;
            let mut pieces: Vec<skia_safe::IRect> = Vec::new();
            for r in rects {
                // SkRect::from_xywh accepts negative dims; we guard
                // against them defensively to avoid the path containing
                // a degenerate sub-region that Skia might treat as
                // "subtract" under some path-fill semantics.
                if r.size.width <= 0.0 || r.size.height <= 0.0 {
                    continue;
                }
                // Snap edges OUTWARD to whole DEVICE pixels, rebuilt in
                // LOGICAL space, so the AA-free clip lands exactly on a
                // device-pixel grid line (no partial-alpha seam). Round
                // the min edges DOWN (floor) and the max edges UP (ceil)
                // in device space → the snapped rect is a SUPERSET of
                // the raw rect (never clips real damage away). Degenerate
                // scale (skew / rotation / non-finite) falls back to the
                // raw fractional rect.
                let sr = if scale_ok {
                    let x0 = r.origin.x;
                    let y0 = r.origin.y;
                    let x1 = r.origin.x + r.size.width;
                    let y1 = r.origin.y + r.size.height;
                    let dx0 = (x0 * sx).floor();
                    let dy0 = (y0 * sy).floor();
                    let dx1 = (x1 * sx).ceil();
                    let dy1 = (y1 * sy).ceil();
                    if whole_pixels {
                        pieces.push(skia_safe::IRect::from_ltrb(
                            (dx0 + m9[2]) as i32,
                            (dy0 + m9[5]) as i32,
                            (dx1 + m9[2]) as i32,
                            (dy1 + m9[5]) as i32,
                        ));
                    }
                    SkRect::from_ltrb(dx0 / sx, dy0 / sy, dx1 / sx, dy1 / sy)
                } else {
                    SkRect::from_xywh(r.origin.x, r.origin.y, r.size.width, r.size.height)
                };
                builder.add_rect(sr, None, None);
                added_any = true;
            }
            // Defensive: if every rect in `rects` was degenerate, skip
            // the clip_path call entirely. An empty SkPath would clip
            // to nothing (the entire canvas would be empty-clipped and
            // subsequent draws would be no-ops) — silent breakage in a
            // pretend-everything-was-painted shape. Leaving the
            // baseline clip in place is the correct degraded behavior.
            if !added_any {
                return;
            }
            let path = builder.detach();
            // ClipOp::Intersect — compose with the baseline whole-
            // canvas clip from begin_frame_into. ClipOp::Replace would
            // discard the baseline (test #7 byte-equality under
            // mutation verifies this is the wrong shape; mutating
            // Intersect → Replace causes pixels outside the damage
            // regions to leak when something draws there).
            //
            // Anti-alias = `false` (HARD clip). The path edges are now
            // snapped to whole device pixels above, so AA would only
            // re-introduce the partial-alpha boundary seam the snap
            // exists to remove. A hard clip on integer device edges is
            // exact.
            canvas.clip_path(&path, Some(skia_safe::ClipOp::Intersect), Some(false));
            let depth = canvas.save_count();
            // **Bug-A** — remember the EXACT clip path so a fresh-surface
            // `clear_active_clip` (which must escape this clip to paint the
            // whole-surface backdrop) can RE-APPLY it afterward, byte-identical,
            // instead of dropping it and painting the widget walk unclipped
            // (the paint-damage erasure). Stored on the concrete painter via a
            // `SkiaTarget` hook so this blanket-impl body reaches it without a
            // generic field. Only the raster `SkiaPainter` (the sole target
            // whose `clear_active_clip` takes the fresh-surface escape) records
            // it; the Metal glue no-ops.
            #[cfg(all(
                feature = "__wgpu-core",
                any(target_os = "macos", windows, target_os = "linux")
            ))]
            self.record_state(crate::__private::compositor::StateOp::ClipPath(
                path.clone(),
            ));
            self.set_damage_clip_path(path);
            self.set_damage_pieces(if whole_pixels { pieces } else { Vec::new() }, depth);
        }
    }

    /// **RC1 partial-repaint engagement gate.** Delegate the public
    /// [`Painter::target_retains_content`] to the by-hand
    /// `SkiaTarget::target_retains_content` glue so the two Skia backends
    /// answer for themselves: `SkiaPainter` (persistent `RasterSurface`)
    /// returns `true` (partial repaint is sound); the compositor's GPU targets
    /// answer for their own retained textures. Default-`true` on the public
    /// trait keeps every non-
    /// Skia / test painter back-compatible.
    fn target_retains_content(&self) -> bool {
        SkiaTarget::target_retains_content(self)
    }

    /// The cache-aware paragraph paint path.
    ///
    /// Consults the per-Painter paint-cache LRU via
    /// [`Paragraph::cache_key`]. On hit, the cached
    /// `Arc<dyn Paragraph>` paints (the freshly-built `paragraph`
    /// passed in is dropped at end-of-call). On miss, the supplied
    /// `paragraph` paints via `Self::draw_paragraph` AND is
    /// inserted under the key so the next frame hits.
    ///
    /// `cache_key()` returning `None` (the trait's default impl —
    /// a path that doesn't track rendering inputs) falls
    /// through to a direct delegation. This is the cache-bypass
    /// path, observably equivalent to `Self::draw_paragraph`.
    fn draw_paragraph_cached(
        &mut self,
        paragraph: Arc<dyn Paragraph>,
        origin: openapp_geo::space::Point<openapp_geo::space::Committed>,
    ) {
        match paragraph.cache_key() {
            Some(key) => {
                // `PaintCache::get` returns an owned `Arc<dyn Paragraph>`
                // clone, so the cache borrow ends here — leaving `self`
                // free for the shared `draw_paragraph` + counter
                // accumulation below (the GPU painter routes through the
                // SAME shared body).
                if let Some(cached) = self.paint_cache().get(&key.inner) {
                    // Hit path: the cached Arc<dyn Paragraph> is
                    // structurally identical to a previously-stored
                    // entry. Paint via the cached entry; the cache
                    // retains its own clone for next frame. The
                    // paragraph passed in is dropped at end-of-call.
                    // Hits use the common draw home.
                    self.draw_paragraph(&*cached, origin);
                } else {
                    // Miss path: paint via the supplied paragraph
                    // (which constructs Skia textlayout output
                    // internally), THEN store the Arc clone under
                    // the key for next-frame re-use.
                    self.draw_paragraph(&*paragraph, origin);
                    self.paint_cache().insert(key.inner, Arc::clone(&paragraph));
                }
            }
            None => {
                // Cache-bypass path: cache_key is None (Phase-1
                // default impl). Fall through to the by-ref method —
                // observably identical to Painter::draw_paragraph.
                self.draw_paragraph(&*paragraph, origin);
            }
        }
    }
}

// ─── SkiaPainter's SkiaTarget glue (the CPU raster backend) ──────────────────
//
// The behavior-preserving refactor (D4 HONEST TRADE): `SkiaPainter` no longer
// carries its own `impl Painter` — it implements ONLY the `SkiaTarget` glue
// (its `raster` canvas / caches / counters / the deferred-clear arm) and gets
// the full `Painter` surface from the blanket above. Every accessor returns the
// SAME fields the old per-method bodies read, so the CPU output is byte-
// identical (the AP#18 goldens-unchanged gate). Reverting this `impl SkiaTarget`
// (and the blanket) re-REDs the p7-02a source-presence witness.
impl SkiaPainter<'_> {
    /// The raster surface ops land on directly: none on a vector page or
    /// while an opacity layer is open.
    fn direct_target(&mut self) -> Option<&mut RasterSurface> {
        if self.vector.is_some() || !self.layers.is_empty() {
            return None;
        }
        if self.overlay_phase {
            self.composite.as_mut()
        } else {
            Some(&mut self.raster)
        }
    }
}

impl SkiaTarget for SkiaPainter<'_> {
    fn is_vector(&self) -> bool {
        self.vector.is_some()
    }
    fn vector_restored(&mut self) {
        if let Some(page) = &mut self.vector {
            page.restored();
        }
    }
    fn vector_clip(&mut self, rect: SkRect) {
        if let Some(page) = &mut self.vector {
            page.clip(rect);
        }
    }
    fn vector_link(&mut self, rect: SkRect, url: &str) {
        if let Some(page) = &mut self.vector {
            page.annotate(rect, url);
        }
    }
    fn vector_destination_link(&mut self, rect: SkRect, destination: crate::PdfDestination) {
        if let Some(page) = &mut self.vector {
            page.destination_link(rect, destination);
        }
    }
    fn vector_destination(&mut self, point: skia_safe::Point, destination: crate::PdfDestination) {
        if let Some(page) = &mut self.vector {
            page.destination(point, destination);
        }
    }
    fn reject_vector_operation(&mut self, operation: &'static str) -> bool {
        if let Some(page) = &mut self.vector {
            page.reject(operation);
            true
        } else {
            false
        }
    }
    fn push_vector_layer(&mut self, opacity: f32) -> bool {
        if let Some(page) = &mut self.vector {
            page.push_layer(opacity);
            true
        } else {
            false
        }
    }
    fn pop_vector_layer(&mut self) -> bool {
        if let Some(page) = &mut self.vector {
            page.pop_layer();
            true
        } else {
            false
        }
    }
    fn defer_shadow(
        &mut self,
        shadow: super::surface::DeferredShadow,
    ) -> Option<super::surface::DeferredShadow> {
        match self.direct_target() {
            Some(target) => target.defer_shadow(shadow),
            None => Some(shadow),
        }
    }
    fn take_deferred_shadow(&mut self) -> Option<super::surface::DeferredShadow> {
        self.direct_target()?.take_deferred_shadow()
    }
    fn layers(&mut self) -> &mut Vec<NativeLayer> {
        &mut self.layers
    }

    fn canvas(&mut self) -> Option<&skia_safe::Canvas> {
        if let Some(page) = &self.vector {
            return Some(page.canvas);
        }
        if let Some(layer) = self.layers.last_mut() {
            layer.accessed();
            return Some(layer.surface.canvas());
        }
        // `RasterSurface::as_mut` returns `Option<&mut Surface>`; the
        // Canvas reference it hands back has all the draw methods take
        // `&self`, matching the old `surface.canvas()` access exactly.
        // w5-139: once the overlay phase engaged, every op lands on the
        // composite destination, never in the store.
        let target = if self.overlay_phase {
            self.composite
                .as_mut()
                .expect("an engaged frame has its composite")
        } else {
            &mut self.raster
        };
        target.drawing().map(|s| s.canvas() as &skia_safe::Canvas)
    }

    fn draw_parts(&mut self) -> DrawParts<'_> {
        if let Some(layer) = self.layers.last_mut() {
            layer.accessed();
        }
        // Disjoint field borrows — the exact no-alias discipline the
        // original `fill_*` bodies hand-coded (`&mut self.gradient_cache`
        // alongside `self.raster.as_mut()`).
        let target = if self.overlay_phase {
            self.composite
                .as_mut()
                .expect("an engaged frame has its composite")
        } else {
            &mut self.raster
        };
        DrawParts {
            canvas: if let Some(page) = &self.vector {
                Some(page.canvas)
            } else if let Some(layer) = self.layers.last_mut() {
                Some(layer.surface.canvas())
            } else {
                target.drawing().map(|s| s.canvas() as &skia_safe::Canvas)
            },
            gradient_cache: &mut self.gradient_cache,
            rounded_coverage: &mut self.rounded_coverage,
            effect_cache: &mut self.effect_cache,
            glyph_count: &mut self.glyph_count,
            fill_pixel_count: &mut self.fill_pixel_count,
        }
    }

    fn image_cache(&mut self) -> &mut ImageCache {
        &mut self.image_cache
    }

    fn shadow_cache(&mut self) -> &mut ShadowCache {
        &mut self.shadow_cache
    }

    #[cfg(test)]
    fn rounded_coverage_for_test(&self) -> &super::rounded_coverage::RoundedCoverage {
        &self.rounded_coverage
    }

    fn paint_cache(&mut self) -> &mut PaintCache {
        &mut self.cache
    }

    fn glyph_count(&self) -> u32 {
        self.glyph_count
    }

    fn fill_pixel_count(&self) -> u64 {
        self.fill_pixel_count
    }

    fn entry_save_count(&self) -> usize {
        self.entry_save_count
    }

    fn needs_full_clear(&self) -> bool {
        self.raster.needs_full_clear()
    }

    fn take_needs_full_clear(&mut self) -> bool {
        self.raster.take_needs_full_clear()
    }

    fn set_damage_clip_path(&mut self, path: skia_safe::Path) {
        self.damage_clip_path = Some(path);
    }

    fn take_damage_clip_path(&mut self) -> Option<skia_safe::Path> {
        self.damage_clip_path.take()
    }

    fn set_damage_pieces(&mut self, pieces: Vec<skia_safe::IRect>, depth: usize) {
        self.damage_pieces = (pieces, depth);
    }

    fn damage_pieces(&self) -> &[skia_safe::IRect] {
        &self.damage_pieces.0
    }

    fn damage_restored(&mut self, depth: usize) {
        if depth < self.damage_pieces.1 {
            self.damage_pieces = (Vec::new(), 0);
        }
    }

    fn target_retains_content(&self) -> bool {
        // A frame whose entry clear consumed the surface arm has no
        // previous scene to reuse; the runtime's existing capability gate
        // must repaint it.
        !self.took_full_clear_this_frame
    }

    /// **The raster backend's SPLIT.** A painter built
    /// from a window's [`WindowPainterState`] engages like the Metal painter:
    /// the store (this frame's tree) is blitted — a full-window OVERWRITE —
    /// onto the per-window composite destination, and every op after this
    /// call draws there. The overlay passes therefore paint over a fresh copy
    /// of the tree on every painted frame and never into the store: an
    /// overlay's anti-aliased rim or translucent shadow cannot composite over
    /// its own earlier pixels. `Runtime::paint` calls this only on a frame
    /// whose overlay passes will paint, so a frame without an overlay is the
    /// single-target path byte for byte (no blit, no second surface).
    /// Idempotent within a frame.
    ///
    /// A bare surface painter (no window state, `composite == None`) has no
    /// composite destination, so it never retargets.
    fn prepare_overlay_target(&mut self) -> bool {
        if self.overlay_phase {
            return true;
        }
        let Some(composite) = self.composite.as_mut() else {
            return false;
        };
        let Some(store) = self.raster.as_mut() else {
            return false;
        };
        let (width, height) = (store.width().max(0) as u32, store.height().max(0) as u32);
        let Some(dest) = composite.ensure(width, height) else {
            return false;
        };
        // The blit overwrites every destination pixel; a fresh allocation's
        // one-shot clear arm has nothing left to do.
        let canvas = dest.canvas();
        canvas.restore_to_count(1);
        canvas.reset_matrix();
        // One copy, store pixels straight into the destination. Drawing the
        // store surface instead snapshots it first (a full-window copy of a
        // mutable bitmap) and then blits the snapshot: two passes over the
        // window for the same bytes.
        let copied = match store.peek_pixels() {
            Some(pixels) => {
                dest.write_pixels_from_pixmap(&pixels, (0, 0));
                true
            }
            None => false,
        };
        let canvas = dest.canvas();
        if !copied {
            let mut overwrite = skia_safe::Paint::default();
            overwrite.set_blend_mode(skia_safe::BlendMode::Src);
            store.draw(
                canvas,
                (0, 0),
                skia_safe::SamplingOptions::default(),
                Some(&overwrite),
            );
        }
        if (self.frame_scale - 1.0).abs() > f32::EPSILON {
            canvas.scale((self.frame_scale, self.frame_scale));
        }
        let _ = composite.take_needs_full_clear();
        self.overlay_phase = true;
        true
    }

    /// `true` ⟺ this frame's ops draw onto the composite
    /// destination.
    fn is_overlay_target(&self) -> bool {
        self.overlay_phase
    }

    fn ink_watch(&mut self) -> Option<&mut super::ink_watch::InkWatch> {
        // Overlay passes draw on the composite, never into the store.
        if self.overlay_phase {
            return None;
        }
        self.ink.as_mut()
    }

    fn ink_begin(&mut self) -> bool {
        self.ink = None;
        if self.vector.is_some() || self.overlay_phase || !self.layers.is_empty() {
            return false;
        }
        // Only a window's retained store has pixels worth moving.
        if self.composite.is_none() {
            return false;
        }
        let Some(store) = self.raster.as_mut() else {
            return false;
        };
        let (width, height) = (store.width(), store.height());
        let mut m9 = [0.0f32; 9];
        store.canvas().local_to_device_as_3x3().get_9(&mut m9);
        if m9[6] != 0.0 || m9[7] != 0.0 || m9[8] != 1.0 {
            return false;
        }
        self.ink = Some(super::ink_watch::InkWatch::new(
            [m9[0], m9[3], m9[1], m9[4], m9[2], m9[5]],
            width,
            height,
            self.frame_scale,
        ));
        true
    }

    fn ink_direct(&mut self) -> bool {
        self.vector.is_none() && !self.overlay_phase && self.layers.is_empty()
    }

    fn may_hold_fills(&mut self) -> bool {
        self.hold_fills
            && self.ink.is_some()
            && SkiaTarget::ink_direct(self)
            && !self.raster.needs_full_clear()
    }

    fn hold_fill(&mut self, area: skia_safe::IRect, ink: super::deferred_fill::Ink) -> bool {
        let pixels = i64::from(area.width()) * i64::from(area.height());
        pixels >= super::deferred_fill::WORTHWHILE
            && SkiaTarget::may_hold_fills(self)
            && self.raster.hold_fill(
                crate::ink::DeviceRect::new(area.left, area.top, area.right, area.bottom),
                ink,
            )
    }

    fn fills_reached(&mut self, reach: super::ink_watch::Reach) {
        self.raster.fills_reached(reach);
    }

    fn settle_fills(&mut self) {
        self.raster.settle_fills();
    }

    fn shadow_over_flats(
        &mut self,
        shadow: &super::surface::DeferredShadow,
        hole: Option<skia_safe::IRect>,
    ) -> Vec<super::surface::ShadowOverFlat> {
        if SkiaTarget::may_hold_fills(self) {
            self.raster.shadow_over_flats(shadow, hole)
        } else {
            Vec::new()
        }
    }

    fn held_flats(&mut self, area: skia_safe::IRect) -> Option<Vec<[u8; 4]>> {
        self.raster.held_flats(crate::ink::DeviceRect::new(
            area.left,
            area.top,
            area.right,
            area.bottom,
        ))
    }

    fn recolor_held(&mut self, area: skia_safe::IRect, to: &[([u8; 4], [u8; 4])]) {
        self.raster.recolor_held(
            crate::ink::DeviceRect::new(area.left, area.top, area.right, area.bottom),
            to,
        );
    }

    fn shift_store(&mut self, rect: crate::ink::DeviceRect, dx: i32, dy: i32) -> bool {
        if self.vector.is_some()
            || self.overlay_phase
            || !self.layers.is_empty()
            || self.took_full_clear_this_frame
            || self.raster.needs_full_clear()
        {
            return false;
        }
        let Some(store) = self.raster.as_mut() else {
            return false;
        };
        let bounds = crate::ink::DeviceRect::new(0, 0, store.width(), store.height());
        if !bounds.contains(rect) || rect.is_empty() {
            return false;
        }
        // The pixels that stay inside `rect` after the move.
        let Some(dest) = rect.translated(dx, dy).intersection(rect) else {
            return false;
        };
        // Move the rows inside the store's own memory: each pixel is copied
        // once. Rows go in the order that never overwrites a row still to be
        // read (moving down, bottom first; moving up, top first); within one
        // row the copy handles overlap itself, which covers a sideways move.
        // A snapshot that shares these pixels must get its own copy first.
        store.notify_content_will_change(skia_safe::surface::ContentChangeMode::Retain);
        let Some(mut pixels) = store.peek_pixels() else {
            return false;
        };
        let row_bytes = pixels.row_bytes();
        let pixel_bytes = pixels.info().bytes_per_pixel();
        if row_bytes == 0 || pixel_bytes == 0 {
            return false;
        }
        let Some(bytes) = pixels.bytes_mut() else {
            return false;
        };
        let span = dest.width() as usize * pixel_bytes;
        let at = |x: i32, y: i32| y as usize * row_bytes + x as usize * pixel_bytes;
        for step in 0..dest.height() {
            let y = if dy > 0 {
                dest.bottom - 1 - step
            } else {
                dest.top + step
            };
            let from = at(dest.left - dx, y - dy);
            let to = at(dest.left, y);
            if from + span > bytes.len() || to + span > bytes.len() {
                // Rows already moved cannot be taken back; the caller
                // repaints the viewport.
                return false;
            }
            bytes.copy_within(from..from + span, to);
        }
        true
    }
}

// ─── Tests ─────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::Rect;
    use super::*;
    use crate::Color;
    use skia_safe::{surfaces, ImageInfo};

    /// A skipped or failed softbuffer present warns exactly
    /// once per latch (a black X11 window must not be silent).
    #[test]
    fn softbuffer_warning_latch_fires_once() {
        let latch = std::sync::atomic::AtomicBool::new(false);
        let mut built = 0;
        let mut msg = || {
            built += 1;
            String::from("frame skipped")
        };
        assert!(warn_softbuffer_once(&latch, &mut msg));
        assert!(!warn_softbuffer_once(&latch, &mut msg));
        assert!(!warn_softbuffer_once(&latch, &mut msg));
        // `log::warn!` evaluates its arguments only when a logger has warn
        // enabled (none in this test), and never after the latch is set.
        assert!(built <= 1, "the message is built at most once, got {built}");
    }

    /// A 100×100 raster surface filled with solid red has
    /// pixel (50, 50) red within ±2 per channel (sRGB rounding tolerance).
    ///
    /// We canonicalise the readback to RGBA8 so the assertion is platform-
    /// independent. The N32 layout differs between macOS arm64 (RGBA) and
    /// macOS x86_64 / Windows (BGRA); reading via `ImageInfo::new(...,
    /// ColorType::RGBA8888, ...)` lets Skia normalise the channels.
    #[test]
    fn skia_painter_renders_solid_red_rect() {
        // Construct a 100×100 raster surface directly. softbuffer requires
        // a real window; the golden harness in P0.12 covers the softbuffer
        // path end-to-end. This unit test exercises the surface ↔ Canvas ↔
        // paint_convert path only.
        let info = ImageInfo::new_n32_premul((100, 100), None);
        let surface = surfaces::raster(&info, None, None).expect("raster surface allocation");

        let mut painter = SkiaPainter::for_test(surface);
        painter.fill_rect(
            Rect::new(0.0, 0.0, 100.0, 100.0),
            &Paint::Solid(Color::rgba(255, 0, 0, 255)),
        );
        let mut surface = painter.into_test_surface().expect("test mode surface");

        // Canonical RGBA8 destination so the channel-reading assertion is
        // platform-independent.
        let canonical = ImageInfo::new(
            (100, 100),
            skia_safe::ColorType::RGBA8888,
            skia_safe::AlphaType::Premul,
            None,
        );
        let mut pixels = vec![0u8; 100 * 100 * 4];
        let read_ok = surface.read_pixels(&canonical, &mut pixels, 100 * 4, (0, 0));
        assert!(read_ok, "read_pixels failed");

        // RGBA8 layout at (50, 50): bytes are [R, G, B, A].
        let i = (50 * 100 + 50) * 4;
        let (r, g, b, a) = (pixels[i], pixels[i + 1], pixels[i + 2], pixels[i + 3]);
        assert!(r >= 253, "red channel too low: {r}");
        assert!(g <= 2, "green channel too high: {g}");
        assert!(b <= 2, "blue channel too high: {b}");
        assert!(a >= 253, "alpha too low: {a}");
    }

    /// **Witness: `clear_active_clip` must not destroy the clip.**
    ///
    /// INVARIANT under test: `clear_active_clip` must leave the caller's
    /// canvas save-stack AND effective clip region EXACTLY as it found them,
    /// in EVERY branch — including the fresh-surface (`needs_full_clear`)
    /// branch. A subsequent draw-through-the-painter must therefore stay
    /// confined to the clip the caller installed; pixels OUTSIDE that clip
    /// must be untouched.
    ///
    /// Mechanism it pins: at HEAD the `needs_full_clear` branch runs
    /// A hard clip and its horizontal mirror cover mirrored pixels, including
    /// at half-pixel edges (the RTL menu row, clipped at `x = 145.5`, lost a
    /// pixel column its LTR twin kept; conf_w308).
    #[test]
    fn a_hard_clip_and_its_mirror_cover_mirrored_pixels() {
        const W: usize = 20;
        let columns = |clip: Rect| -> Vec<bool> {
            let info = ImageInfo::new_n32_premul((W as i32, 1), None);
            let surface = surfaces::raster(&info, None, None).expect("raster surface");
            let mut painter = SkiaPainter::for_test(surface);
            painter.save();
            painter.clip_rect(clip);
            painter.fill_rect(
                Rect::new(0.0, 0.0, W as f32, 1.0),
                &Paint::Solid(Color::rgba(0, 0, 0, 255)),
            );
            painter.restore();
            let mut surface = painter.into_test_surface().expect("test mode surface");
            let canonical = ImageInfo::new(
                (W as i32, 1),
                skia_safe::ColorType::RGBA8888,
                skia_safe::AlphaType::Premul,
                None,
            );
            let mut px = vec![0u8; W * 4];
            assert!(surface.read_pixels(&canonical, &mut px, W * 4, (0, 0)));
            px.chunks_exact(4).map(|p| p[3] > 0).collect()
        };
        for (left, right) in [(5.5, 12.5), (5.25, 12.75), (5.0, 12.0), (5.5, 12.0)] {
            let ltr = columns(Rect::new(left, 0.0, right - left, 1.0));
            let mut rtl = columns(Rect::new(W as f32 - right, 0.0, right - left, 1.0));
            rtl.reverse();
            assert_eq!(ltr, rtl, "clip [{left}, {right}) and its mirror");
        }
    }

    /// `canvas.restore_to_count(entry_save_count)` MID-METHOD, dropping the
    /// caller's damage clip (installed via `save()` + `clip_to_damage_rects`),
    /// then re-pushes bare `save()`s WITHOUT re-applying the clip. The
    /// subsequent `fill_rect` below then paints UNCLIPPED across the whole
    /// surface — the erasure mechanism. RED at HEAD (outside-clip pixels get
    /// overwritten); GREEN once the escape no longer destroys the caller clip.
    #[test]
    fn clear_active_clip_preserves_caller_clip_on_fresh_surface() {
        // Fresh raster surface → `for_test` arms `needs_full_clear=true`
        // (RasterSurface::with_existing), exactly the production fresh/realloc
        // state, and (unlike `with_cache_config`) does NOT consume the arm —
        // so `clear_active_clip`'s fresh-surface branch fires here.
        let info = ImageInfo::new_n32_premul((100, 100), None);
        let surface = surfaces::raster(&info, None, None).expect("raster surface allocation");
        let mut painter = SkiaPainter::for_test(surface);

        // Seed the WHOLE surface with an opaque sentinel (green) so any
        // unclipped overwrite is detectable, and so the DstOver paint-behind
        // (which only fills transparent pixels) is a no-op on this seed —
        // isolating the clip-destruction failure from the backdrop fill.
        painter.fill_rect(
            Rect::new(0.0, 0.0, 100.0, 100.0),
            &Paint::Solid(Color::rgba(0, 255, 0, 255)),
        );

        // Caller installs a damage clip confined to a 20×20 top-left square,
        // exactly as `Runtime::paint` does (save() + clip_to_damage_rects).
        painter.save();
        painter.clip_to_damage_rects(&[openapp_geo::Rect::new(0.0, 0.0, 20.0, 20.0)]);

        // The deferred damage clear (clip-bounded) + the fresh-surface backdrop
        // escape. Must NOT destroy the caller's 20×20 clip.
        painter.clear_active_clip(Color::rgba(30, 30, 30, 255));

        // A container painting its full opaque background — as the card
        // (id=18) does. Under a preserved clip this is confined to the 20×20
        // square; if the clip was destroyed it paints everywhere (erasure).
        painter.fill_rect(
            Rect::new(0.0, 0.0, 100.0, 100.0),
            &Paint::Solid(Color::rgba(200, 0, 0, 255)),
        );

        painter.restore();
        let mut surface = painter.into_test_surface().expect("test mode surface");

        let canonical = ImageInfo::new(
            (100, 100),
            skia_safe::ColorType::RGBA8888,
            skia_safe::AlphaType::Premul,
            None,
        );
        let mut pixels = vec![0u8; 100 * 100 * 4];
        assert!(
            surface.read_pixels(&canonical, &mut pixels, 100 * 4, (0, 0)),
            "read_pixels failed"
        );
        let at = |x: usize, y: usize| -> (u8, u8, u8, u8) {
            let i = (y * 100 + x) * 4;
            (pixels[i], pixels[i + 1], pixels[i + 2], pixels[i + 3])
        };

        // OUTSIDE the caller's clip (e.g. (60,60)): must still be the green
        // sentinel — the red container fill must NOT have leaked here.
        let (r, g, b, _a) = at(60, 60);
        assert!(
            g >= 200 && r <= 40 && b <= 40,
            "off-clip pixel (60,60) was overwritten — clip destroyed by \
             clear_active_clip: expected green sentinel, got ({r},{g},{b})"
        );

        // INSIDE the clip (e.g. (5,5)): the red container fill IS expected —
        // proves the clip is not merely empty (i.e. the drawing did happen).
        let (r2, g2, _b2, _a2) = at(5, 5);
        assert!(
            r2 >= 200 && g2 <= 40,
            "in-clip pixel (5,5) not painted red — the in-clip draw itself \
             failed, so the off-clip assertion above would be vacuous: got \
             ({r2},{g2},..)"
        );
    }

    // ===================================================================
    // C4 — `Paint::Image` skia image shader (src-rect honoring) witnesses.
    //
    // Each pins REAL rasterized pixels through the
    // `for_test → fill_rect → into_test_surface → read_pixels` chain,
    // canonicalised to RGBA8888 for platform independence (macOS arm64
    // kN32 = RGBA, others = BGRA). A `Paint::Image` fill must sample the
    // decoded bitmap — at the pre-fix white stub every one of (a)/(b)/(d)
    // reddens because the sampled pixel is opaque white, not the fixture
    // color; (c) is the None-backing fallback pin (white by design).
    // ===================================================================

    /// Read a raster surface into a canonical RGBA8888 buffer (row-major,
    /// 4 bytes/pixel). Pairs with [`px`] for pixel sampling.
    fn read_rgba(surface: &mut skia_safe::Surface, w: i32, h: i32) -> Vec<u8> {
        let info = ImageInfo::new(
            (w, h),
            skia_safe::ColorType::RGBA8888,
            skia_safe::AlphaType::Premul,
            None,
        );
        let mut pixels = vec![0u8; (w * h * 4) as usize];
        assert!(
            surface.read_pixels(&info, &mut pixels, (w * 4) as usize, (0, 0)),
            "read_pixels failed"
        );
        pixels
    }

    /// Sample `(x, y)` from a canonical RGBA8888 buffer of width `w`.
    fn px(pixels: &[u8], w: usize, x: usize, y: usize) -> (u8, u8, u8, u8) {
        let i = (y * w + x) * 4;
        (pixels[i], pixels[i + 1], pixels[i + 2], pixels[i + 3])
    }

    /// **C4 witness (a).** A `fill_rect` with a `Paint::Image` backed by a
    /// solid-red PNG fixture samples the fixture red at the dest center —
    /// NOT the pre-fix opaque white. Distinguishes a real image shader
    /// from the white stub.
    #[test]
    fn image_fill_paints_fixture_color_not_white() {
        let bytes = crate::test_support::fixtures::sample_png_bytes(4, 4, [255, 0, 0, 255]);
        let image = crate::Image::from_encoded_bytes(&bytes).expect("decode red fixture");
        let paint = Paint::Image(crate::ImagePaint { image, src: None });

        let info = ImageInfo::new_n32_premul((100, 100), None);
        let surface = surfaces::raster(&info, None, None).expect("raster surface allocation");
        let mut painter = SkiaPainter::for_test(surface);
        painter.fill_rect(Rect::new(0.0, 0.0, 100.0, 100.0), &paint);
        let mut surface = painter.into_test_surface().expect("test mode surface");

        let pixels = read_rgba(&mut surface, 100, 100);
        let (r, g, b, a) = px(&pixels, 100, 50, 50);
        assert!(
            r >= 253,
            "red channel too low — expected fixture red, got {r}"
        );
        assert!(
            g <= 2,
            "green channel too high — image not sampled, got {g}"
        );
        assert!(b <= 2, "blue channel too high — image not sampled, got {b}");
        assert!(a >= 253, "alpha too low: {a}");
    }

    /// **C4 witness (b).** `ImagePaint::src` selects a sub-rectangle: a 2×2
    /// four-color fixture with `src = (1,0,1,1)` (top-right texel = green)
    /// samples green at the dest center, and a control with
    /// `src = (0,0,1,1)` (top-left texel = red) samples red — proving the
    /// `src` rect actually drives the `rect_2_rect` local matrix, not just
    /// "some non-white pixel". At the white stub both paint white, both
    /// discriminators collapse.
    #[test]
    fn image_fill_src_rect_selects_quadrant() {
        // texels: [top_left, top_right, bottom_left, bottom_right]
        let quad = crate::test_support::fixtures::quad_png_bytes([
            [255, 0, 0, 255],   // TL = red
            [0, 255, 0, 255],   // TR = green
            [0, 0, 255, 255],   // BL = blue
            [255, 255, 0, 255], // BR = yellow
        ]);
        let image = crate::Image::from_encoded_bytes(&quad).expect("decode quad fixture");

        let sample =
            |src: openapp_geo::space::Rect<openapp_geo::space::ImagePixels>| -> (u8, u8, u8, u8) {
                let paint = Paint::Image(crate::ImagePaint {
                    image: image.clone(),
                    src: Some(src),
                });
                let info = ImageInfo::new_n32_premul((100, 100), None);
                let surface =
                    surfaces::raster(&info, None, None).expect("raster surface allocation");
                let mut painter = SkiaPainter::for_test(surface);
                painter.fill_rect(Rect::new(0.0, 0.0, 100.0, 100.0), &paint);
                let mut surface = painter.into_test_surface().expect("test mode surface");
                let pixels = read_rgba(&mut surface, 100, 100);
                px(&pixels, 100, 50, 50)
            };

        // src = top-right texel → green.
        let (r_tr, g_tr, b_tr, _) = sample(openapp_geo::space::Rect::<
            openapp_geo::space::ImagePixels,
        >::new(1.0, 0.0, 1.0, 1.0));
        assert!(
            g_tr >= 253 && r_tr <= 2 && b_tr <= 2,
            "src=(1,0,1,1) should select the green TR texel, got ({r_tr},{g_tr},{b_tr})"
        );

        // control: src = top-left texel → red.
        let (r_tl, g_tl, b_tl, _) = sample(openapp_geo::space::Rect::<
            openapp_geo::space::ImagePixels,
        >::new(0.0, 0.0, 1.0, 1.0));
        assert!(
            r_tl >= 253 && g_tl <= 2 && b_tl <= 2,
            "src=(0,0,1,1) should select the red TL texel, got ({r_tl},{g_tl},{b_tl})"
        );

        // The two sub-rects must resolve to DIFFERENT colors — the
        // discriminator that collapses to white==white under the stub.
        assert_ne!(
            (r_tr, g_tr, b_tr),
            (r_tl, g_tl, b_tl),
            "distinct src sub-rects sampled the same color — src ignored"
        );
    }

    /// **Fallback pin.** A
    /// `Paint::Image` whose backing has no decoded Skia handle
    /// (`Image::error_placeholder()`) must NOT panic and must fall back to
    /// the documented opaque-white output. This is GREEN both before
    /// and after the fix — its job is to prove the None branch never
    /// routes through `to_shader` and never panics, not to pin the shader
    /// mechanism.
    #[test]
    fn image_fill_none_backing_falls_back_no_panic() {
        let paint = Paint::Image(crate::ImagePaint {
            image: crate::Image::error_placeholder(),
            src: None,
        });
        let info = ImageInfo::new_n32_premul((100, 100), None);
        let surface = surfaces::raster(&info, None, None).expect("raster surface allocation");
        let mut painter = SkiaPainter::for_test(surface);
        painter.fill_rect(Rect::new(0.0, 0.0, 100.0, 100.0), &paint);
        let mut surface = painter.into_test_surface().expect("test mode surface");

        let pixels = read_rgba(&mut surface, 100, 100);
        let (r, g, b, a) = px(&pixels, 100, 50, 50);
        assert!(
            r >= 253 && g >= 253 && b >= 253 && a >= 253,
            "None-backed image should fall back to opaque white, got ({r},{g},{b},{a})"
        );
    }

    /// **C4 witness (d).** The cache arm (`fill_rect` →
    /// `apply_paint_source_with_cache`) and the non-cache arm
    /// (`build_fill_paint` → `apply_paint_source`) produce IDENTICAL pixels
    /// for the same `Paint::Image`, AND both equal the fixture red. The
    /// equality is anchored to the fixture color on purpose: a bare
    /// `S1 == S2` proxy stays GREEN under the symmetric white revert (both
    /// arms white together) — vacuous. Anchoring to red makes parity
    /// attack the real shared shader helper.
    #[test]
    fn image_fill_cache_and_noncache_arms_pixel_parity() {
        let bytes = crate::test_support::fixtures::sample_png_bytes(4, 4, [255, 0, 0, 255]);
        let image = crate::Image::from_encoded_bytes(&bytes).expect("decode red fixture");
        let paint = Paint::Image(crate::ImagePaint { image, src: None });
        let dest = Rect::new(0.0, 0.0, 100.0, 100.0);

        // Cache arm — via the production `fill_rect` path.
        let info = ImageInfo::new_n32_premul((100, 100), None);
        let s1 = surfaces::raster(&info, None, None).expect("raster surface allocation");
        let mut painter = SkiaPainter::for_test(s1);
        painter.fill_rect(dest, &paint);
        let mut s1 = painter.into_test_surface().expect("test mode surface");
        let p1 = read_rgba(&mut s1, 100, 100);

        // Non-cache arm — build the SkPaint directly and draw it onto a
        // fresh raster canvas.
        let sk_paint = paint_convert::build_fill_paint(&paint, Some(dest));
        let mut s2 = surfaces::raster(&info, None, None).expect("raster surface allocation");
        {
            let canvas = s2.canvas();
            let r = SkRect::from_xywh(
                dest.origin.x,
                dest.origin.y,
                dest.size.width,
                dest.size.height,
            );
            canvas.draw_rect(r, &sk_paint);
        }
        let p2 = read_rgba(&mut s2, 100, 100);

        // Both arms must be the fixture red at the center …
        let (r1, g1, b1, _) = px(&p1, 100, 50, 50);
        assert!(
            r1 >= 253 && g1 <= 2 && b1 <= 2,
            "cache arm not fixture red, got ({r1},{g1},{b1})"
        );
        let (r2, g2, b2, _) = px(&p2, 100, 50, 50);
        assert!(
            r2 >= 253 && g2 <= 2 && b2 <= 2,
            "non-cache arm not fixture red, got ({r2},{g2},{b2})"
        );

        // … and byte-identical (the rect covers the whole surface on
        // integer boundaries, so there are no partial-coverage AA edges).
        assert_eq!(p1, p2, "cache and non-cache arms diverged pixel-wise");
    }

    /// A stored template has no fully transparent outer row or column, and
    /// the trim moves nothing: placed at its origin on an empty picture it
    /// is, pixel for pixel, the untrimmed full raster of the same shadow.
    /// A faint shadow with a wide blur loses a large part of its bytes.
    #[test]
    fn a_stored_shadow_template_has_no_empty_margin() {
        let shadow = Shadow {
            color: Color::rgba(0, 0, 0, 40),
            offset: openapp_geo::space::Point::new(0.0, 4.0),
            blur: 18.0,
            spread: 0.0,
        };
        let path = Path::rounded_rect(Rect::new(0.0, 0.0, 400.0, 300.0), 12.0);
        let skia_path = path.skia.as_ref().expect("skia path");
        let scale = 2.0;
        let read = |image: &skia_safe::Image| -> Vec<u8> {
            let (w, h) = (image.width(), image.height());
            let mut pixels = vec![0u8; (w * h * 4) as usize];
            assert!(image.read_pixels(
                &ImageInfo::new_n32_premul((w, h), None),
                &mut pixels,
                (w * 4) as usize,
                (0, 0),
                skia_safe::image::CachingHint::Disallow,
            ));
            pixels
        };
        let full = build_shadow_raster(skia_path, &shadow, scale, (0.0, 0.0)).expect("full");
        let whole = (full.image.width(), full.image.height());
        // No stretch: the template is the whole shadow, trimmed.
        let kept = cut_shadow_template(full.clone(), (None, None), (0, 0)).expect("template");
        let (w, h) = (kept.image.width(), kept.image.height());
        let pixels = read(&kept.image);
        let alpha = |x: i32, y: i32| pixels[((y * w + x) * 4 + 3) as usize];
        assert!((0..w).any(|x| alpha(x, 0) != 0), "top row is empty");
        assert!((0..w).any(|x| alpha(x, h - 1) != 0), "bottom row is empty");
        assert!((0..h).any(|y| alpha(0, y) != 0), "left column is empty");
        assert!(
            (0..h).any(|y| alpha(w - 1, y) != 0),
            "right column is empty"
        );
        assert!(
            i64::from(w) * i64::from(h) * 10 < i64::from(whole.0) * i64::from(whole.1) * 9,
            "{w}x{h} kept of {}x{}",
            whole.0,
            whole.1
        );
        assert_eq!(kept.width, w as f32 / scale);
        assert_eq!(kept.height, h as f32 / scale);
        assert_eq!(kept.off_x, kept.origin_px.0 as f32 / scale);
        assert_eq!(kept.off_y, kept.origin_px.1 as f32 / scale);
        // Back at its origin, it is the full raster.
        let moved = (
            kept.origin_px.0 - full.origin_px.0,
            kept.origin_px.1 - full.origin_px.1,
        );
        let before = read(&full.image);
        for y in 0..whole.1 {
            for x in 0..whole.0 {
                let at = ((y * whole.0 + x) * 4) as usize;
                let (kx, ky) = (x - moved.0, y - moved.1);
                let expected: &[u8] = if kx >= 0 && ky >= 0 && kx < w && ky < h {
                    let from = ((ky * w + kx) * 4) as usize;
                    &pixels[from..from + 4]
                } else {
                    &[0, 0, 0, 0]
                };
                assert_eq!(&before[at..at + 4], expected, "pixel {x},{y}");
            }
        }
    }

    /// The nine-slice blit draws whole images under cell clips, with the
    /// stretched parts covered by repeat tiles. Its result must be the
    /// template stretched pixel by pixel and composited once: here that
    /// stretched image is built by hand and drawn whole. Checked over a noisy
    /// background, for a generated and a cut template, with a canvas clip
    /// that begins inside a tile, a blit partly off the surface, and holes.
    #[test]
    fn shadow_template_blit_equals_the_stretched_template() {
        use crate::shadow_cache::SHADOW_TILE;
        let (width, height) = (700i32, 520i32);
        let info = ImageInfo::new_n32_premul((width, height), None);
        let background = {
            let mut pixels = vec![0u8; (width * height * 4) as usize];
            let mut seed = 0x9e37_79b9u32;
            for (index, pixel) in pixels.chunks_exact_mut(4).enumerate() {
                seed ^= seed << 13;
                seed ^= seed >> 17;
                seed ^= seed << 5;
                let alpha = if index % 3 == 0 { 255 } else { seed >> 24 };
                for (channel, shift) in [0u32, 8, 16].into_iter().enumerate() {
                    pixel[channel] = (((seed >> shift) & 255) * alpha / 255) as u8;
                }
                pixel[3] = alpha as u8;
            }
            skia_safe::images::raster_from_data(
                &info,
                skia_safe::Data::new_copy(&pixels),
                (width * 4) as usize,
            )
            .expect("background")
        };
        let render = |draw: &dyn Fn(&skia_safe::Canvas)| -> Vec<u8> {
            let mut surface = surfaces::raster(&info, None, None).expect("surface");
            let mut source = skia_safe::Paint::default();
            source.set_blend_mode(skia_safe::BlendMode::Src);
            surface
                .canvas()
                .draw_image(&background, (0, 0), Some(&source));
            draw(surface.canvas());
            let mut pixels = vec![0u8; (width * height * 4) as usize];
            assert!(surface.read_pixels(&info, &mut pixels, (width * 4) as usize, (0, 0)));
            pixels
        };
        // The template with `extra` copies of its stretch column / row
        // inserted, as one image.
        let stretched = |raster: &ShadowRaster, extra: (i32, i32)| -> skia_safe::Image {
            let (tw, th) = (raster.image.width(), raster.image.height());
            let template_info = ImageInfo::new_n32_premul((tw, th), None);
            let mut template = vec![0u8; (tw * th * 4) as usize];
            assert!(raster.image.read_pixels(
                &template_info,
                &mut template,
                (tw * 4) as usize,
                (0, 0),
                skia_safe::image::CachingHint::Disallow,
            ));
            let source = |at: i32, stretch: Option<i32>, extra: i32| match stretch {
                Some(c) if at > c + extra => at - extra,
                Some(c) if at > c => c,
                _ => at,
            };
            let ex = raster.stretch.0.map_or(0, |_| extra.0);
            let ey = raster.stretch.1.map_or(0, |_| extra.1);
            let (w, h) = (tw + ex, th + ey);
            let mut pixels = Vec::with_capacity((w * h * 4) as usize);
            for y in 0..h {
                let sy = source(y, raster.stretch.1, ey);
                for x in 0..w {
                    let sx = source(x, raster.stretch.0, ex);
                    let at = ((sy * tw + sx) * 4) as usize;
                    pixels.extend_from_slice(&template[at..at + 4]);
                }
            }
            skia_safe::images::raster_from_data(
                &ImageInfo::new_n32_premul((w, h), None),
                skia_safe::Data::new_copy(&pixels),
                (w * 4) as usize,
            )
            .expect("stretched image")
        };
        let shadow = |blur: f32, dy: f32| Shadow {
            color: Color::rgba(20, 60, 200, 150),
            offset: openapp_geo::space::Point::new(0.0, dy),
            blur,
            spread: 0.0,
        };
        let uniform = Path::rounded_rect(Rect::new(0.0, 0.0, 300.0, 210.0), 9.0);
        let mut checked = 0;
        for (label, path, shadow, generated) in [
            ("generated", &uniform, shadow(6.0, 3.0), true),
            ("cut", &uniform, shadow(5.0, 2.0), false),
        ] {
            let skia_path = path.skia.as_ref().expect("skia path");
            let scale = 2.0;
            let plan = plan_shadow_entry(skia_path, &shadow, scale, (0.0, 0.0), true);
            assert!(
                plan.extra.0 > 3 * SHADOW_TILE && plan.extra.1 > 3 * SHADOW_TILE,
                "{label}: both axes repeat several tiles, extra {:?}",
                plan.extra
            );
            let raster = if generated {
                build_shadow_template(
                    skia_path,
                    &shadow,
                    scale,
                    (0.0, 0.0),
                    plan.slice,
                    plan.extra,
                )
            } else {
                build_shadow_raster(skia_path, &shadow, scale, (0.0, 0.0))
                    .and_then(|full| cut_shadow_template(full, plan.slice, plan.extra))
            }
            .expect("template");
            assert!(
                raster.tiles.across.is_some()
                    && raster.tiles.down.is_some()
                    && raster.tiles.centre.is_some(),
                "{label}: a template stretched on both axes carries all three tiles"
            );
            let whole = stretched(&raster, plan.extra);
            let hole_sets: [&[skia_safe::IRect]; 2] = [
                &[],
                &[
                    skia_safe::IRect::from_ltrb(90, 131, 610, 388),
                    skia_safe::IRect::from_ltrb(133, 77, 571, 440),
                ],
            ];
            for origin in [(31i32, 23i32), (-170, -95), (260, 190)] {
                for clip in [
                    None,
                    Some(skia_safe::IRect::from_ltrb(157, 141, 533, 409)),
                    Some(skia_safe::IRect::from_ltrb(0, 0, 97, 520)),
                ] {
                    for holes in hole_sets {
                        let got = render(&|canvas| {
                            canvas.save();
                            canvas.scale((1.5, 1.5));
                            if let Some(clip) = clip {
                                canvas.reset_matrix();
                                canvas.clip_irect(clip, None);
                                canvas.scale((1.5, 1.5));
                            }
                            blit_shadow_template(
                                canvas,
                                &raster,
                                (origin.0 as f32, origin.1 as f32),
                                plan.extra,
                                holes,
                            );
                            assert_eq!(
                                canvas.local_to_device_as_3x3().scale_x(),
                                1.5,
                                "the blit restores the canvas matrix"
                            );
                            canvas.restore();
                        });
                        let want = render(&|canvas| {
                            canvas.save();
                            if let Some(clip) = clip {
                                canvas.clip_irect(clip, None);
                            }
                            for hole in holes {
                                canvas.clip_rect(
                                    SkRect::from(*hole),
                                    Some(skia_safe::ClipOp::Difference),
                                    Some(false),
                                );
                            }
                            canvas.draw_image(&whole, (origin.0 as f32, origin.1 as f32), None);
                            canvas.restore();
                        });
                        assert!(
                            got == want,
                            "{label}: blit at {origin:?}, clip {clip:?}, {} holes differs from \
                             the stretched template",
                            holes.len()
                        );
                        checked += 1;
                    }
                }
            }
        }
        assert_eq!(checked, 36);
    }

    /// Cold CPU shadow-build cost per casting shape (fresh cache each sample):
    /// plan + build + nine-slice cut, as `draw_shadow` runs it on a miss.
    #[test]
    fn shadow_build_cost() {
        let card = |w: f32, h: f32, r: f32, blur: f32, dy: f32| {
            (
                Path::rounded_rect(Rect::new(30.0, 40.0, w, h), r),
                Shadow {
                    color: Color::rgba(0, 0, 0, 40),
                    offset: openapp_geo::space::Point::new(0.0, dy),
                    blur,
                    spread: 0.0,
                },
            )
        };
        for (label, (path, shadow)) in [
            ("field 480x40 r6 b2", card(480.0, 40.0, 6.0, 2.0, 1.0)),
            ("card 300x120 r12 b4", card(300.0, 120.0, 12.0, 4.0, 1.0)),
            ("panel 840x330 r12 b4", card(840.0, 330.0, 12.0, 4.0, 1.0)),
            ("panel 840x1260 r12 b4", card(840.0, 1260.0, 12.0, 4.0, 1.0)),
            (
                "dialog 520x360 r16 b24",
                card(520.0, 360.0, 16.0, 24.0, 8.0),
            ),
        ] {
            let skia_path = path.skia.as_ref().expect("skia path");
            let scale = 2.0;
            let median = |sorted: &[u128]| sorted[sorted.len() / 2] as f64;
            let mut samples = Vec::new();
            let mut bytes = 0;
            for _ in 0..crate::test_samples(9) {
                let start = std::time::Instant::now();
                let plan = plan_shadow_entry(skia_path, &shadow, scale, (0.0, 0.0), true);
                let full =
                    build_shadow_raster(skia_path, &shadow, scale, (0.0, 0.0)).expect("raster");
                let raster = if plan.slice == (None, None) {
                    full
                } else {
                    cut_shadow_template(full, plan.slice, plan.extra).expect("template")
                };
                samples.push(start.elapsed().as_nanos());
                bytes = raster.image.width() * raster.image.height() * 4;
                std::hint::black_box(&raster);
            }
            samples.sort_unstable();
            let mut generated = Vec::new();
            let mut generated_bytes = 0;
            for _ in 0..crate::test_samples(41) {
                let start = std::time::Instant::now();
                let plan = plan_shadow_entry(skia_path, &shadow, scale, (0.0, 0.0), true);
                assert!(plan.generated);
                let raster = build_shadow_template(
                    skia_path,
                    &shadow,
                    scale,
                    (0.0, 0.0),
                    plan.slice,
                    plan.extra,
                )
                .expect("template");
                generated.push(start.elapsed().as_nanos());
                generated_bytes = raster.image.width() * raster.image.height() * 4;
                std::hint::black_box(&raster);
            }
            generated.sort_unstable();
            eprintln!(
                "SHADOW-BUILD {label}: filter median_us={:.1} bytes={bytes} | generated median_us={:.1} min_us={:.1} bytes={generated_bytes} | speedup={:.0}x",
                median(&samples) / 1e3,
                median(&generated) / 1e3,
                generated[0] as f64 / 1e3,
                median(&samples) / median(&generated)
            );
        }
    }
}
